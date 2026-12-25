//! Session state (`kAudioUnitProperty_ClassInfo`): the property list that a
//! host stores in its project or in an `.aupreset` file.
//!
//! The dictionary has the keys that Apple's `AUBase` writes. Its `data` is in
//! the format of `AUBase` as well: for the global scope, a list of parameter
//! IDs and values, all big-endian.
#![cfg(target_os = "macos")]

use core::ffi::c_void;

use core_foundation::base::{CFType, TCFType};
use core_foundation::data::CFData;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;

/// The name of a state that was not loaded from a preset
pub(crate) const UNTITLED: &str = "Untitled";

/// What identifies a component: its type, subtype and manufacturer
pub(crate) type ComponentCodes = [u32; 3];

const CODE_KEYS: [&str; 3] = ["type", "subtype", "manufacturer"];

/// Creates the property list for these parameter values. The caller owns it.
pub(crate) fn create_class_info(
    codes: ComponentCodes,
    name: &str,
    values: &[(u32, f32)],
) -> CFDictionaryRef {
    let mut entries = vec![
        (CFString::new("version"), CFNumber::from(0).as_CFType()),
        (CFString::new("name"), CFString::new(name).as_CFType()),
        (
            CFString::new("data"),
            CFData::from_buffer(&encode(values)).as_CFType(),
        ),
    ];
    for (key, code) in CODE_KEYS.into_iter().zip(codes) {
        // Four-character codes are signed 32-bit numbers in these files.
        entries.push((CFString::new(key), CFNumber::from(code as i32).as_CFType()));
    }
    let dictionary = CFDictionary::from_CFType_pairs(&entries);
    let reference = dictionary.as_concrete_TypeRef();
    std::mem::forget(dictionary);
    reference
}

/// The preset name and parameter values in a property list, or `None` if it
/// is damaged or belongs to another component.
///
/// # Safety
/// `class_info` must be null or a valid Core Foundation object.
pub(crate) unsafe fn read_class_info(
    class_info: *const c_void,
    codes: ComponentCodes,
) -> Option<(String, Vec<(u32, f32)>)> {
    if class_info.is_null() {
        return None;
    }
    let object = unsafe { CFType::wrap_under_get_rule(class_info) };
    if !object.instance_of::<CFDictionary>() {
        return None;
    }
    let dictionary: CFDictionary<CFString, CFType> =
        unsafe { CFDictionary::wrap_under_get_rule(class_info as CFDictionaryRef) };
    let get = |key: &str| {
        dictionary
            .find(CFString::new(key))
            .map(|value| value.clone())
    };

    for (key, code) in CODE_KEYS.into_iter().zip(codes) {
        let stored = get(key)?.downcast::<CFNumber>()?.to_i64()?;
        if stored as u32 != code {
            return None;
        }
    }
    let name = get("name")
        .and_then(|name| name.downcast::<CFString>())
        .map_or_else(|| UNTITLED.to_string(), |name| name.to_string());
    let values = decode(get("data")?.downcast::<CFData>()?.bytes())?;
    Some((name, values))
}

fn encode(values: &[(u32, f32)]) -> Vec<u8> {
    let mut data = Vec::with_capacity(12 + 8 * values.len());
    // Global scope, element 0
    data.extend([0; 8]);
    data.extend((values.len() as u32).to_be_bytes());
    for (id, value) in values {
        data.extend(id.to_be_bytes());
        data.extend(value.to_bits().to_be_bytes());
    }
    data
}

fn decode(data: &[u8]) -> Option<Vec<(u32, f32)>> {
    let word = |bytes: &[u8]| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let (header, body) = data.split_at_checked(12)?;
    let size = (word(&header[8..]) as usize).checked_mul(8)?;
    let values = body
        .get(..size)?
        .chunks_exact(8)
        .map(|entry| (word(entry), f32::from_bits(word(&entry[4..]))))
        .collect();
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_round_trips_and_damaged_data_is_rejected() {
        let values = [(1, 0.25), (0xFFFF_FFFF, 1.0)];
        let data = encode(&values);
        assert_eq!(data[8..16], [0, 0, 0, 2, 0, 0, 0, 1]);
        assert_eq!(decode(&data).unwrap(), values);
        for len in 0..data.len() {
            assert_eq!(decode(&data[..len]), None);
        }
        assert_eq!(decode(&[0xFF; 20]), None);
    }

    #[test]
    fn class_info_round_trips_for_the_same_component_only() {
        let codes = [u32::from_be_bytes(*b"aufx"), 2, 0xF000_0000];
        let class_info = create_class_info(codes, "Warm", &[(7, 0.5)]);
        let pointer = class_info as *const c_void;
        unsafe {
            assert_eq!(
                read_class_info(pointer, codes),
                Some(("Warm".to_string(), vec![(7, 0.5)]))
            );
            assert_eq!(read_class_info(pointer, [1, 2, 3]), None);
            assert_eq!(read_class_info(std::ptr::null(), codes), None);
            let string = CFString::new("not a dictionary");
            assert_eq!(read_class_info(string.as_CFTypeRef(), codes), None);
            drop(CFDictionary::<CFString, CFType>::wrap_under_create_rule(
                class_info,
            ));
        }
    }
}
