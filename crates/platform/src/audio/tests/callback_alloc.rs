//! The production device callbacks must not touch the heap, including on a
//! buffer larger than the device advertised.
//!
//! `tests/realtime_alloc.rs` measures `Resampler::fill` alone. These tests run
//! the closures `build_stream` actually hands the host, so the playback-clock
//! record, the `Source` dispatch and the `i16` chunk-and-convert path are all
//! inside the measured window. A fake [`OutputDevice`] captures each closure;
//! no audio device is involved.

use std::alloc::{GlobalAlloc, Layout, System};
use std::any::Any;
use std::cell::Cell;
use std::sync::Mutex;

use super::super::stream::OutputStream;
use super::*;

thread_local! {
    /// Heap operations on *this* thread. `const`-initialised and non-`Drop`,
    /// so reading it never itself allocates or registers a TLS destructor.
    static HEAP_OPS: Cell<usize> = const { Cell::new(0) };
}

fn heap_ops() -> usize {
    HEAP_OPS.with(Cell::get)
}

fn record_heap_op() {
    let _ = HEAP_OPS.try_with(|ops| ops.set(ops.get() + 1));
}

/// The system allocator, counting every heap operation per thread:
/// allocations, reallocations and frees alike, since a free on the audio
/// thread is as much a heap touch as an allocation.
struct Counting;

// SAFETY: every method forwards directly to `System`, which upholds the
// `GlobalAlloc` contract; the counter is a thread-local `Cell` update that
// never re-enters the allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_heap_op();
        // SAFETY: `layout` comes straight from the caller, who already owes
        // `GlobalAlloc::alloc` its contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record_heap_op();
        // SAFETY: `ptr`/`layout` come from a matching `System` allocation,
        // since every allocating method here forwards to `System`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_heap_op();
        // SAFETY: as `dealloc`; the caller owes `GlobalAlloc::realloc` its
        // contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_heap_op();
        // SAFETY: as `alloc`.
        unsafe { System.alloc_zeroed(layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The data callback `build_stream` registered, for sample type `T`.
type DataFn<T> = Box<dyn FnMut(&mut [T], &cpal::OutputCallbackInfo) + Send>;

/// A device that keeps the data callback it is handed instead of opening a
/// stream.
#[derive(Default)]
struct CaptureDevice(Mutex<Option<Box<dyn Any + Send>>>);

/// The stream the capture device returns; it drives nothing.
struct CaptureStream;

impl OutputStream for CaptureStream {
    fn play(&self) -> Result<(), cpal::Error> {
        Ok(())
    }

    fn pause(&self) -> Result<(), cpal::Error> {
        Ok(())
    }
}

impl OutputDevice for CaptureDevice {
    type Stream = CaptureStream;

    fn supported_output_configs(
        &self,
    ) -> Result<Vec<cpal::SupportedStreamConfigRange>, cpal::Error> {
        Ok(Vec::new())
    }

    fn build_output_stream<T, D, E>(
        &self,
        _config: cpal::StreamConfig,
        data_callback: D,
        _error_callback: E,
        _timeout: Option<std::time::Duration>,
    ) -> Result<CaptureStream, cpal::Error>
    where
        T: cpal::SizedSample + 'static,
        D: FnMut(&mut [T], &cpal::OutputCallbackInfo) + Send + 'static,
        E: FnMut(cpal::Error) + Send + 'static,
    {
        let data: DataFn<T> = Box::new(data_callback);
        *self.0.lock().unwrap() = Some(Box::new(data));
        Ok(CaptureStream)
    }
}

const ADVERTISED_FRAMES: u32 = 512;
const DEVICE_RATE: u32 = 48_000;

/// Build the production stream for `format`, capture its callback, and assert
/// it is heap-free at the advertised size and at four times that.
fn assert_callback_does_not_allocate<T: cpal::SizedSample + Default + 'static>(
    format: cpal::SampleFormat,
) {
    let channels = usize::from(AudioOutput::CHANNELS);
    let config = cpal::SupportedStreamConfig::new(
        AudioOutput::CHANNELS,
        DEVICE_RATE,
        cpal::SupportedBufferSize::Range {
            min: 64,
            max: ADVERTISED_FRAMES,
        },
        format,
    );
    let (producer, consumer) = ring_buffer(1 << 16);
    let source = source_for_device(
        consumer,
        AudioOutput::CHANNELS,
        DEVICE_RATE,
        ADVERTISED_FRAMES as usize,
    )
    .unwrap();
    let device = CaptureDevice::default();
    let Ok(_stream) = build_stream(
        &device,
        &config,
        source,
        Arc::new(AtomicU64::new(0)),
        Arc::new(StreamHealth::default()),
        Arc::new(PlaybackClock::new()),
    ) else {
        panic!("the capture device never fails a build");
    };
    let mut slot = device.0.lock().unwrap();
    let callback = slot
        .as_mut()
        .expect("build_stream registered a data callback")
        .downcast_mut::<DataFn<T>>()
        .expect("the callback has the requested sample type");

    let pcm = vec![0.25_f32; 1 << 14];
    let info = cpal::OutputCallbackInfo::new(cpal::OutputStreamTimestamp {
        callback: cpal::StreamInstant::ZERO,
        playback: cpal::StreamInstant::from_millis(10),
    });
    // Steady state first: prime the interpolator and settle every buffer,
    // outside the measured window.
    let mut advertised = vec![T::default(); ADVERTISED_FRAMES as usize * channels];
    let _ = producer.push(&pcm);
    callback(&mut advertised, &info);

    // Each case refills the ring, then measures one callback of `samples`.
    // Setup stays outside the window. Four times the advertised size is what
    // a stressed backend can hand over; the last case exceeds the `i16`
    // scratch buffer's whole capacity (with a short final chunk), so the
    // callback must chunk rather than grow it.
    let cases = [
        ("advertised-size", ADVERTISED_FRAMES as usize * channels),
        ("oversized", 4 * ADVERTISED_FRAMES as usize * channels),
        ("past-scratch", 5 * DEFAULT_SCRATCH_SAMPLES / 2),
    ];
    for (name, samples) in cases {
        let mut data = vec![T::default(); samples];
        for _ in 0..3 {
            let _ = producer.push(&pcm);
        }
        let before = heap_ops();
        callback(&mut data, &info);
        let ops = heap_ops() - before;
        assert_eq!(
            ops, 0,
            "{format:?} {name} callback ({samples} samples) performed {ops} heap operation(s)"
        );
    }
}

#[test]
fn production_f32_callback_does_not_allocate() {
    assert_callback_does_not_allocate::<f32>(cpal::SampleFormat::F32);
}

#[test]
fn production_i16_callback_does_not_allocate() {
    assert_callback_does_not_allocate::<i16>(cpal::SampleFormat::I16);
}

/// The counter must see a free, or a callback that drops a buffer in the
/// measured window would read as heap-free.
#[test]
fn counter_sees_a_dealloc() {
    let held: Vec<u8> = Vec::with_capacity(64);
    let before = heap_ops();
    drop(std::hint::black_box(held));
    assert_eq!(heap_ops() - before, 1, "dropping a heap buffer must count");
}
