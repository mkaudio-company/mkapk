//! Bridge functions the C++ shim's `VstProcessor` (`cpp/VstProcessor.cpp`)
//! calls into via `cpp/VstBridge.h`. `vst3_entry!` wires each of these into
//! a concrete `#[unsafe(no_mangle)] extern "C" fn` for whichever
//! `mkapk_host::Processor` a plugin project supplies; nothing here is
//! specific to one plugin.
use std::os::raw::c_void;

use mkapk_host::{
    ChannelBuffers, MidiMessage, NormalizedValue, ParameterId, ParameterInfo, Processor,
};

/// Constructs a transient processor just to answer a bus-layout query --
/// never touches the real, persistent per-instance processor created by
/// [`create`]. Parameter metadata (below) comes from `vst3_entry!`'s own
/// `parameters:` field instead, matching this crate's public macro API.
pub fn input_channels(make_processor: &mut dyn FnMut() -> Box<dyn Processor>) -> u32 {
    make_processor().channel_layout().input_channels
}

pub fn output_channels(make_processor: &mut dyn FnMut() -> Box<dyn Processor>) -> u32 {
    make_processor().channel_layout().output_channels
}

pub fn accepts_midi(make_processor: &mut dyn FnMut() -> Box<dyn Processor>) -> bool {
    make_processor().accepts_midi()
}

pub fn parameter_count(parameters: &[ParameterInfo]) -> i32 {
    parameters.len() as i32
}

fn parameter(parameters: &[ParameterInfo], index: i32) -> Option<&ParameterInfo> {
    parameters.get(usize::try_from(index).ok()?)
}

pub fn parameter_id(parameters: &[ParameterInfo], index: i32) -> u32 {
    parameter(parameters, index).map_or(0, |info| info.id.0)
}

/// Writes up to `out_capacity` UTF-16 code units (including a trailing
/// NUL) of the parameter's display name into `out`; returns the unit count
/// written, or -1 (and an empty name) if `index` is out of range.
///
/// # Safety
/// `out` must be valid for `out_capacity` writable `u16`s -- upheld by this
/// crate's C++ shim, the only caller.
pub unsafe fn parameter_name(
    parameters: &[ParameterInfo],
    index: i32,
    out: *mut u16,
    out_capacity: i32,
) -> i32 {
    if out.is_null() || out_capacity <= 0 {
        return -1;
    }
    let Some(info) = parameter(parameters, index) else {
        unsafe { *out = 0 };
        return -1;
    };
    let mut units: Vec<u16> = info.name.encode_utf16().collect();
    units.truncate((out_capacity as usize).saturating_sub(1));
    units.push(0);
    unsafe {
        std::ptr::copy_nonoverlapping(units.as_ptr(), out, units.len());
    }
    units.len() as i32
}

pub fn parameter_default(parameters: &[ParameterInfo], index: i32) -> f64 {
    parameter(parameters, index).map_or(0.0, |info| info.default_value.get())
}

pub fn parameter_step_count(parameters: &[ParameterInfo], index: i32) -> i32 {
    parameter(parameters, index)
        .and_then(|info| info.step_count)
        .unwrap_or(0) as i32
}

pub fn midi_cc_to_param(midi_cc_map: &[(u8, ParameterId)], midi_cc_number: i32) -> Option<u32> {
    let cc = u8::try_from(midi_cc_number).ok()?;
    midi_cc_map
        .iter()
        .find(|(mapped_cc, _)| *mapped_cc == cc)
        .map(|(_, id)| id.0)
}

/// One boxed `dyn Processor` per real plugin instance, exactly matching a
/// host's one-`IComponent`-per-plugin-instance lifetime -- created and
/// destroyed by the C++ shim's `VstProcessor` constructor/destructor.
pub fn create(make_processor: &mut dyn FnMut() -> Box<dyn Processor>) -> *mut c_void {
    let boxed: Box<Box<dyn Processor>> = Box::new(make_processor());
    Box::into_raw(boxed) as *mut c_void
}

/// # Safety
/// `handle` must be a still-live pointer previously returned by [`create`],
/// not yet destroyed.
pub unsafe fn destroy(handle: *mut c_void) {
    unsafe {
        drop(Box::from_raw(handle as *mut Box<dyn Processor>));
    }
}

/// # Safety
/// `handle` must be a still-live pointer previously returned by [`create`].
unsafe fn with_processor<'a>(handle: *mut c_void) -> &'a mut Box<dyn Processor> {
    unsafe { &mut *(handle as *mut Box<dyn Processor>) }
}

/// # Safety
/// `handle` must be a still-live pointer previously returned by [`create`].
pub unsafe fn prepare(handle: *mut c_void, sample_rate: f64, max_samples_per_block: i32) {
    unsafe {
        with_processor(handle).prepare(sample_rate, max_samples_per_block.max(0) as usize);
    }
}

/// # Safety
/// `handle` must be a still-live pointer previously returned by [`create`].
pub unsafe fn set_parameter(handle: *mut c_void, param_id: u32, normalized_value: f64) {
    unsafe {
        with_processor(handle).set_parameter(
            ParameterId(param_id),
            NormalizedValue::new(normalized_value),
        );
    }
}

/// # Safety
/// `handle` must be a still-live pointer previously returned by [`create`].
pub unsafe fn get_parameter(handle: *mut c_void, param_id: u32) -> f64 {
    unsafe {
        with_processor(handle)
            .parameter_value(ParameterId(param_id))
            .get()
    }
}

/// # Safety
/// `handle` must be a still-live pointer previously returned by [`create`].
pub unsafe fn handle_midi(handle: *mut c_void, status: u8, data1: u8, data2: u8) {
    if let Some(message) = MidiMessage::from_bytes(status, data1, data2) {
        unsafe {
            with_processor(handle).handle_midi(message);
        }
    }
}

/// # Safety
/// `handle` must be a still-live pointer previously returned by [`create`];
/// `inputs`/`outputs` must each be valid for `num_inputs`/`num_outputs`
/// `float*` entries, each of those valid for `num_frames` samples -- upheld
/// by this crate's C++ shim, the only caller.
pub unsafe fn process(
    handle: *mut c_void,
    inputs: *const *const f32,
    num_inputs: i32,
    outputs: *const *mut f32,
    num_outputs: i32,
    num_frames: i32,
) {
    // Hosts may flush parameters with an empty block and null buffers.
    if num_frames <= 0 {
        return;
    }
    let num_frames = num_frames as usize;
    // SAFETY: the caller guarantees both channel arrays; a null channel is
    // passed on as an empty one.
    unsafe {
        let inputs = channel_pointers(inputs, num_inputs).iter().map(|&channel| {
            if channel.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(channel, num_frames)
            }
        });
        let outputs = channel_pointers(outputs, num_outputs)
            .iter()
            .map(|&channel| {
                if channel.is_null() {
                    &mut [][..]
                } else {
                    std::slice::from_raw_parts_mut(channel, num_frames)
                }
            });
        ChannelBuffers::new(inputs, outputs).process(&mut **with_processor(handle));
    }
}

/// # Safety
/// `channels` must be null or valid for `count` reads for as long as `'a`.
unsafe fn channel_pointers<'a, T>(channels: *const T, count: i32) -> &'a [T] {
    if channels.is_null() || count <= 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(channels, count as usize) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkapk_host::ChannelLayout;

    struct Doubler;

    impl Processor for Doubler {
        fn prepare(&mut self, _sample_rate: f64, _max_block_size: usize) {}
        fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
            for (input, output) in inputs.iter().zip(outputs) {
                for (x, y) in input.iter().zip(output.iter_mut()) {
                    *y = x * 2.0;
                }
            }
        }
        fn reset(&mut self) {}
        fn channel_layout(&self) -> ChannelLayout {
            ChannelLayout::default()
        }
        fn parameters(&self) -> &[ParameterInfo] {
            &[]
        }
        fn set_parameter(&mut self, _id: ParameterId, _value: NormalizedValue) {}
        fn parameter_value(&self, _id: ParameterId) -> NormalizedValue {
            NormalizedValue::new(0.0)
        }
    }

    #[test]
    fn process_tolerates_empty_blocks_and_null_channels() {
        let handle = create(&mut || Box::new(Doubler));
        let input = [1.0_f32, 2.0];
        let mut output = [0.0_f32; 2];
        let inputs = [std::ptr::null(), input.as_ptr()];
        let outputs = [std::ptr::null_mut(), output.as_mut_ptr()];
        unsafe {
            process(handle, std::ptr::null(), 2, std::ptr::null(), 2, 0);
            process(handle, std::ptr::null(), 2, std::ptr::null(), 2, 2);
            process(handle, inputs.as_ptr(), 2, outputs.as_ptr(), 2, 2);
            destroy(handle);
        }
        assert_eq!(output, [2.0, 4.0]);
    }

    #[test]
    fn unknown_parameter_indices_are_harmless() {
        let mut name = [1_u16; 4];
        assert_eq!(parameter_id(&[], 0), 0);
        assert_eq!(parameter_default(&[], -1), 0.0);
        assert_eq!(parameter_step_count(&[], 3), 0);
        let written = unsafe { parameter_name(&[], 0, name.as_mut_ptr(), 4) };
        assert_eq!((written, name[0]), (-1, 0));
    }
}
