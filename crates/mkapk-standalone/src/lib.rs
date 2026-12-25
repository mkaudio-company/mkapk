//! Standalone desktop host: runs a `Processor` against real audio input and
//! output devices (via `cpal`) alongside a real window running a
//! `PluginEditor`, connected through the existing
//! `LockFreeParameterGateway`.
//!
//! Real capture and playback are two independently-scheduled `cpal`
//! streams; a lock-free ring buffer (`ringbuf`) bridges captured samples
//! from the input stream's callback to the output stream's callback
//! without blocking either audio thread. If no input device is selected
//! (or the selected one can't be opened), a fixed, quiet sine test tone is
//! fed in as "input" instead, so the processing pipeline stays audible
//! end-to-end even without a capture device.
#![deny(unsafe_code)]
#![allow(unexpected_cfgs, deprecated)]

use std::sync::Arc;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use mkapk_core::Sizef;
use mkapk_host::{
    ChannelBuffers, EditorHost, LockFreeParameterGateway, MidiEventQueue, MidiMessage,
    NormalizedValue, ParameterGateway, ParameterId, PeakMeter, PluginEditor, Processor,
    apply_pending_midi, apply_pending_parameters,
};
use ringbuf::HeapRb;
use ringbuf::traits::{Consumer, Observer, Producer, Split};

#[cfg(target_os = "macos")]
#[macro_use]
extern crate objc;

#[cfg(target_os = "macos")]
mod device_picker;
#[cfg(target_os = "macos")]
mod main_window;

/// Standalone window configuration.
pub struct StandaloneConfig {
    pub width: u32,
    pub height: u32,
}

impl Default for StandaloneConfig {
    fn default() -> Self {
        Self {
            width: 400,
            height: 300,
        }
    }
}

struct StandaloneEditorHost {
    gateway: Arc<LockFreeParameterGateway>,
}

impl EditorHost for StandaloneEditorHost {
    fn request_resize(&self, _size: Sizef) {}

    fn start_parameter_gesture(&self, id: ParameterId) {
        self.gateway.begin_gesture(id);
    }

    fn end_parameter_gesture(&self, id: ParameterId) {
        self.gateway.end_gesture(id);
    }

    fn set_parameter_normalized(&self, id: ParameterId, value: NormalizedValue) {
        self.gateway.set_normalized(id, value);
    }
}

/// Runs `processor` against real (user-selected, on macOS) audio input and
/// output devices and `editor` in a real window, blocking until the window
/// is closed.
///
/// `processor` and `editor` should share the same `Arc<LockFreeParameterGateway>`
/// (construct one, clone it into the processor-driving code and pass the
/// other clone into the editor) so UI parameter changes reach the audio
/// thread and vice versa; `meter` should likewise be the same `PeakMeter`
/// given to the editor, so the peak level this function measures from the
/// real output stream reaches whatever level meter the UI draws; see
/// `plugins/gain` for a full example.
pub fn run<P, E>(
    processor: P,
    gateway: Arc<LockFreeParameterGateway>,
    meter: PeakMeter,
    mut editor: E,
    config: StandaloneConfig,
) where
    P: Processor + Send + 'static,
    E: PluginEditor + 'static,
{
    #[cfg(target_os = "macos")]
    let (output_device, input_device) = match device_picker::pick_devices() {
        Some(devices) => (Some(devices.output), devices.input),
        None => (None, None),
    };
    // No picker UI on this platform yet, so fall back to the host's own
    // defaults directly (unlike macOS, there's no way to express "the user
    // deliberately chose no input" here).
    #[cfg(not(target_os = "macos"))]
    let (output_device, input_device): (Option<cpal::Device>, Option<cpal::Device>) = {
        let host = cpal::default_host();
        (None, host.default_input_device())
    };

    let _streams = build_audio_stream(
        processor,
        gateway.clone(),
        meter,
        output_device,
        input_device,
    );
    if _streams.is_none() {
        eprintln!(
            "mkapk-standalone: no usable audio output device found in this environment; running UI only"
        );
    }

    // The main window's chrome (the native NSWindow) comes from mkgraphic on
    // macOS; the plugin's own content view inside it is created and driven
    // by this project's rendering pipeline (see `main_window`). mkgraphic's
    // cross-platform Window/App facade doesn't cover Windows yet, so that
    // platform still uses mkapk-test-host's own window creation.
    #[cfg(target_os = "macos")]
    let (window, parent_handle) =
        main_window::MainWindow::create(&app_name(), config.width, config.height);
    #[cfg(not(target_os = "macos"))]
    let (window, parent_handle) = mkapk_test_host::create_host_window(config.width, config.height);

    let host = StandaloneEditorHost { gateway };
    editor.open(parent_handle, &host);
    editor.resize(Sizef::new(config.width as f32, config.height as f32));

    // On macOS, the editor wires its own view's mouse handling directly
    // (see `mkapk_mac::paint_view`) as part of `open()`. `mkapk-test-host`'s
    // Win32 window, by contrast, owns the only `wndproc` we get a chance to
    // hook on Windows, so it needs the sink installed from here instead;
    // `mkapk_test_host::attach_mouse_input` owns the unsafe raw-pointer
    // capture this requires (this crate forbids unsafe code itself).
    #[cfg(not(target_os = "macos"))]
    mkapk_test_host::attach_mouse_input(&window, &mut editor);

    while window.pump_events() {
        editor.idle();
        std::thread::sleep(Duration::from_millis(16));
    }

    editor.close();
    window.destroy();
}

/// The name of the running application, for the window title.
#[cfg(target_os = "macos")]
fn app_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .unwrap_or_else(|| "mkapk".to_owned())
}

/// Maximum frames processed per `Processor::process` call. cpal callback
/// buffer sizes can vary by host/device; the reusable scratch buffers are
/// sized to this, and larger callback buffers are processed in several blocks
/// rather than growing allocations at run time.
const MAX_BLOCK_SIZE: usize = 4096;

/// Both `cpal` streams plus the real MIDI input connection (if any) behind
/// [`build_audio_stream`]. Kept alive together by whoever calls
/// `build_audio_stream`: dropping any of them stops it.
#[allow(dead_code)]
struct AudioStreams {
    output: cpal::Stream,
    input: Option<cpal::Stream>,
    midi_input: Option<midir::MidiInputConnection<()>>,
}

/// Opens the first available real MIDI input port (no picker UI yet, same
/// as this crate's non-macOS audio-input fallback) and forwards every
/// channel-voice message it receives into `queue`. Returns `None` if no
/// MIDI input exists in this environment -- not a hard requirement, since a
/// processor that accepts MIDI should still run (just never receive any)
/// when there's no MIDI hardware/virtual port to read from.
fn open_midi_input(queue: Arc<MidiEventQueue>) -> Option<midir::MidiInputConnection<()>> {
    let input = midir::MidiInput::new("mkapk-standalone").ok()?;
    let ports = input.ports();
    let port = ports.first()?;
    input
        .connect(
            port,
            "mkapk-standalone-input",
            move |_timestamp_micros, bytes, ()| {
                let status = *bytes.first().unwrap_or(&0);
                let data1 = bytes.get(1).copied().unwrap_or(0);
                let data2 = bytes.get(2).copied().unwrap_or(0);
                if let Some(message) = MidiMessage::from_bytes(status, data1, data2) {
                    queue.push(message);
                }
            },
            (),
        )
        .ok()
}

/// Number of `MAX_BLOCK_SIZE`-sized blocks of slack the input->output ring
/// buffer holds, absorbing scheduling jitter between the two independently
/// scheduled `cpal` callback threads without ever blocking either of them.
const RING_BUFFER_BLOCKS: usize = 8;

fn build_audio_stream<P>(
    mut processor: P,
    gateway: Arc<LockFreeParameterGateway>,
    meter: PeakMeter,
    output_device: Option<cpal::Device>,
    input_device: Option<cpal::Device>,
) -> Option<AudioStreams>
where
    P: Processor + Send + 'static,
{
    let host = cpal::default_host();
    let output_device = output_device.or_else(|| host.default_output_device())?;
    let supported_output_config = output_device.default_output_config().ok()?;
    if supported_output_config.sample_format() != cpal::SampleFormat::F32 {
        // MVP: only the F32 sample format is handled.
        return None;
    }
    let output_stream_config: cpal::StreamConfig = supported_output_config.into();

    let sample_rate = output_stream_config.sample_rate.0 as f64;
    let output_channels = output_stream_config.channels as usize;
    processor.prepare(sample_rate, MAX_BLOCK_SIZE);

    // Only open a MIDI input port at all when the processor actually wants
    // MIDI -- an effect with no use for it shouldn't pay for a MIDI input
    // thread or claim a system MIDI port it never reads.
    let midi_queue = processor
        .accepts_midi()
        .then(|| Arc::new(MidiEventQueue::default()));
    let midi_input = midi_queue.as_ref().cloned().and_then(open_midi_input);
    if midi_queue.is_some() && midi_input.is_none() {
        eprintln!(
            "mkapk-standalone: this processor accepts MIDI, but no MIDI input port was found in this environment"
        );
    }

    // Try to open a real capture stream matching the output's sample rate.
    // If none was selected, or the selected device can't supply that rate,
    // real capture is skipped entirely and a quiet test tone fills `inputs`
    // instead (see `BlockRenderer::read_input`), so the
    // processing pipeline stays audible end-to-end regardless.
    let input_setup = input_device.as_ref().and_then(|device| {
        let supported = device.default_input_config().ok()?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return None;
        }
        if supported.sample_rate().0 != output_stream_config.sample_rate.0 {
            eprintln!(
                "mkapk-standalone: input device sample rate ({} Hz) doesn't match the output device's ({} Hz); falling back to a test tone",
                supported.sample_rate().0,
                output_stream_config.sample_rate.0
            );
            return None;
        }
        let channels = supported.channels() as usize;
        let input_stream_config: cpal::StreamConfig = supported.into();

        let rb = HeapRb::<f32>::new(MAX_BLOCK_SIZE * channels.max(1) * RING_BUFFER_BLOCKS);
        let (mut producer, consumer) = rb.split();

        let err_fn = |err| eprintln!("mkapk-standalone: input stream error: {err}");
        let stream = device
            .build_input_stream(
                &input_stream_config,
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    // Dropping overflow (rather than blocking) is the
                    // correct real-time-safe choice here: the ring buffer
                    // is sized generously, so overflow only happens if the
                    // output thread has stalled, in which case losing a
                    // few samples is preferable to stalling capture too.
                    // Only whole frames may be dropped, or every later sample
                    // would end up in the wrong channel.
                    let _ = producer.push_slice(whole_frames(
                        data,
                        channels,
                        producer.vacant_len(),
                    ));
                },
                err_fn,
                None,
            )
            .ok()?;
        stream.play().ok()?;
        Some((stream, consumer, channels))
    });

    let (input_stream, capture) = match input_setup {
        Some((stream, consumer, channels)) => (Some(stream), Some((consumer, channels))),
        None => (None, None),
    };

    let mut renderer = BlockRenderer::new(processor, output_channels, capture, sample_rate);
    let err_fn = |err| eprintln!("mkapk-standalone: audio stream error: {err}");

    let output_stream = output_device
        .build_output_stream(
            &output_stream_config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                apply_pending_parameters(&gateway, &mut renderer.processor);
                if let Some(queue) = midi_queue.as_ref() {
                    apply_pending_midi(queue, &mut renderer.processor);
                }
                meter.write(renderer.render(data));
            },
            err_fn,
            None,
        )
        .ok()?;

    output_stream.play().ok()?;
    Some(AudioStreams {
        output: output_stream,
        input: input_stream,
        midi_input,
    })
}

/// The longest run of complete `channels`-sample frames of `data` that fits
/// into `space` samples.
fn whole_frames(data: &[f32], channels: usize, space: usize) -> &[f32] {
    let channels = channels.max(1);
    &data[..data.len().min(space) / channels * channels]
}

/// Renders interleaved device buffers of any length through a processor, in
/// blocks of at most [`MAX_BLOCK_SIZE`] frames, without allocating.
struct BlockRenderer<P, C> {
    processor: P,
    device_channels: usize,
    /// Interleaved captured samples and their channel count; `None` feeds the
    /// processor a test tone.
    capture: Option<(C, usize)>,
    interleaved: Vec<f32>,
    inputs: Vec<Vec<f32>>,
    outputs: Vec<Vec<f32>>,
    tone_phase: f32,
    tone_increment: f32,
}

impl<P: Processor, C: Consumer<Item = f32>> BlockRenderer<P, C> {
    fn new(
        processor: P,
        device_channels: usize,
        capture: Option<(C, usize)>,
        sample_rate: f64,
    ) -> Self {
        let layout = processor.channel_layout();
        let captured_channels = capture.as_ref().map_or(0, |(_, channels)| *channels);
        Self {
            processor,
            device_channels: device_channels.max(1),
            capture,
            interleaved: vec![0.0; MAX_BLOCK_SIZE * captured_channels],
            inputs: vec![vec![0.0; MAX_BLOCK_SIZE]; layout.input_channels as usize],
            outputs: vec![vec![0.0; MAX_BLOCK_SIZE]; layout.output_channels as usize],
            tone_phase: 0.0,
            tone_increment: 220.0 * core::f32::consts::TAU / sample_rate as f32,
        }
    }

    /// Fills `data` and returns the peak level of what was rendered.
    fn render(&mut self, data: &mut [f32]) -> f32 {
        let mut peak = 0.0_f32;
        for block in data.chunks_mut(MAX_BLOCK_SIZE * self.device_channels) {
            peak = peak.max(self.render_block(block));
        }
        peak
    }

    fn render_block(&mut self, block: &mut [f32]) -> f32 {
        let frames = block.len() / self.device_channels;
        self.read_input(frames);

        let mut buffers = ChannelBuffers::new(
            self.inputs.iter().map(|channel| &channel[..frames]),
            self.outputs.iter_mut().map(|channel| {
                let channel = &mut channel[..frames];
                channel.fill(0.0);
                channel
            }),
        );
        buffers.process(&mut self.processor);
        let peak = buffers.output_peak();

        // A device with more channels than the processor repeats the last one,
        // so that a mono processor is heard on both speakers.
        for (index, frame) in block.chunks_mut(self.device_channels).enumerate() {
            for (ch, sample) in frame.iter_mut().enumerate() {
                *sample = match self.outputs.len() {
                    0 => 0.0,
                    count => self.outputs[ch.min(count - 1)][index],
                };
            }
        }
        peak
    }

    fn read_input(&mut self, frames: usize) {
        match self.capture.as_mut() {
            Some((consumer, channels)) => {
                let channels = *channels;
                let interleaved = &mut self.interleaved[..frames * channels];
                let filled = consumer.pop_slice(interleaved);
                // Zero-fill whatever the ring buffer couldn't supply yet
                // (e.g. right after the stream starts) instead of reusing
                // stale samples.
                interleaved[filled..].fill(0.0);
                for (ch, input) in self.inputs.iter_mut().enumerate() {
                    let source = ch.min(channels.saturating_sub(1));
                    for (sample, frame) in input.iter_mut().zip(interleaved.chunks_exact(channels))
                    {
                        *sample = frame[source];
                    }
                }
            }
            None => {
                let Some((first, rest)) = self.inputs.split_first_mut() else {
                    return;
                };
                for sample in &mut first[..frames] {
                    *sample = self.tone_phase.sin() * 0.05;
                    self.tone_phase =
                        (self.tone_phase + self.tone_increment) % core::f32::consts::TAU;
                }
                for other in rest {
                    other[..frames].copy_from_slice(&first[..frames]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkapk_host::{ChannelLayout, ParameterInfo};
    use ringbuf::HeapCons;

    /// Copies its inputs, or outputs ones if it has none.
    struct Copy(ChannelLayout);

    impl Processor for Copy {
        fn prepare(&mut self, _sample_rate: f64, _max_block_size: usize) {}
        fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
            assert_eq!(inputs.len(), self.0.input_channels as usize);
            for (ch, output) in outputs.iter_mut().enumerate() {
                assert!(output.len() <= MAX_BLOCK_SIZE);
                match inputs.get(ch) {
                    Some(input) => output.copy_from_slice(input),
                    None => output.fill(1.0),
                }
            }
        }
        fn reset(&mut self) {}
        fn channel_layout(&self) -> ChannelLayout {
            self.0
        }
        fn parameters(&self) -> &[ParameterInfo] {
            &[]
        }
        fn set_parameter(&mut self, _id: ParameterId, _value: NormalizedValue) {}
        fn parameter_value(&self, _id: ParameterId) -> NormalizedValue {
            NormalizedValue::new(0.0)
        }
    }

    fn layout(input_channels: u32, output_channels: u32) -> ChannelLayout {
        ChannelLayout {
            input_channels,
            output_channels,
        }
    }

    #[test]
    fn long_buffers_are_rendered_to_the_end() {
        let mut renderer =
            BlockRenderer::<_, HeapCons<f32>>::new(Copy(layout(0, 1)), 2, None, 48_000.0);
        let mut data = vec![0.0; (MAX_BLOCK_SIZE * 2 + 100) * 2];
        assert_eq!(renderer.render(&mut data), 1.0);
        assert!(data.iter().all(|&sample| sample == 1.0));
    }

    #[test]
    fn captured_channels_stay_in_order() {
        let (mut producer, consumer) = HeapRb::<f32>::new(7).split();
        // Three frames fit; the fourth must be dropped whole.
        let captured = [1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 4.0, -4.0];
        producer.push_slice(whole_frames(&captured, 2, producer.vacant_len()));
        let mut renderer = BlockRenderer::new(Copy(layout(2, 2)), 2, Some((consumer, 2)), 48_000.0);
        let mut data = [9.0; 8];
        renderer.render(&mut data);
        assert_eq!(data, [1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 0.0, 0.0]);
    }
}
