//! Temporary before/after benchmark. Not part of the proposed fix.
//! Run release, explicitly enabling gpui/bench-support and headless-renderer.
//! This image-only scene never shapes text. The CPU renderer, application,
//! window, atlas, image paint and foreground dispatcher are real.
use std::{
    cell::{Cell, RefCell},
    env,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    AtlasTextureId, AtlasTextureKind, BenchAppContext, BenchMeasurement, BenchReport, BgraImage,
    Bounds, Context, Corners, DevicePixels, ImageFrame, IntoElement, NoopTextSystem, PlatformAtlas,
    PlatformHeadlessRenderer, Render, RenderImage, Scene, Size, Styled, Window, bench_platform,
    canvas, point, private::criterion::Criterion, px, size,
};
use gpui_renderer_cpu::CpuHeadlessRenderer;

const PITCH: usize = 90;
const SIDE: usize = 80;
const COLS: usize = 4;

#[derive(Default)]
struct Audit {
    capture: Cell<bool>,
    digest: Cell<u64>,
    presented: Cell<usize>,
    start: Cell<Option<Instant>>,
    samples: RefCell<Vec<u64>>,
    initial_texture: Cell<Option<usize>>,
    latest_texture: Cell<usize>,
}

struct Observed {
    actual: CpuHeadlessRenderer,
    audit: Rc<Audit>,
}

impl PlatformHeadlessRenderer for Observed {
    fn sprite_atlas(&self) -> Rc<dyn PlatformAtlas> {
        self.actual.sprite_atlas()
    }

    fn supports_backdrop_effects(&self) -> bool {
        false
    }

    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> gpui::Result<BgraImage> {
        self.actual.render_scene_to_image(scene, size)
    }

    fn render_scene(&mut self, scene: &Scene, size: Size<DevicePixels>) -> gpui::Result<()> {
        let audit = &self.audit;
        if audit.capture.get() {
            // All readbacks, memory accounting and pixel comparisons are outside measured frames.
            let atlas = self.actual.sprite_atlas();
            let id = AtlasTextureId {
                index: 0,
                kind: AtlasTextureKind::Polychrome,
            };
            if !scene.polychrome_sprites.is_empty() && audit.initial_texture.get().is_none() {
                audit.initial_texture.set(Some(atlas.texture_bytes(id)));
            }
            let image = self.actual.render_scene_to_image(scene, size)?;
            let digest = image
                .as_bytes()
                .iter()
                .fold(0xcbf29ce484222325u64, |h, &b| {
                    (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
                });
            audit.digest.set(digest);
            audit.latest_texture.set(atlas.texture_bytes(id));
        } else {
            self.actual.render_scene(scene, size)?;
        }
        if let Some(start) = audit.start.take() {
            audit
                .samples
                .borrow_mut()
                .push(start.elapsed().as_nanos() as u64);
        }
        audit.presented.set(audit.presented.get() + 1);
        Ok(())
    }
}

struct Gallery {
    images: Rc<[Arc<RenderImage>]>,
    offset: u8,
}

impl Render for Gallery {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let images = self.images.clone();
        let offset = self.offset as usize;
        let scale = w.scale_factor();
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                let logical = |n: usize| px(n as f32 / scale);
                for (i, image) in images.iter().enumerate() {
                    let rect = Bounds::new(
                        point(
                            logical(i % COLS * PITCH),
                            logical(i / COLS * PITCH + offset),
                        ),
                        size(logical(SIDE), logical(SIDE)),
                    );
                    w.paint_image(rect, rect, Corners::default(), image.clone(), 0, false)
                        .unwrap();
                }
            },
        )
        .size_full()
    }
}

fn value(name: &str, default: usize, min: usize, max: usize) -> usize {
    let v = env::var(name)
        .ok()
        .map(|v| v.parse::<usize>().unwrap())
        .unwrap_or(default);
    assert!((min..=max).contains(&v), "{name} out of range");
    v
}

#[test]
#[ignore = "explicit release measurement, no test-support"]
fn timed_gallery() {
    assert!(!cfg!(debug_assertions), "must run --release");
    let count = value("DOT_BENCH_TILES", 12, 1, 32);
    let side = value("DOT_BENCH_SIDE", 640, 128, 768);
    let quick = value("DOT_BENCH_QUICK", 1, 0, 1) == 1;
    let images: Rc<[Arc<RenderImage>]> = (0..count)
        .map(|i| {
            let pixel = [37 + (i * 3) as u8, 73 + (i * 2) as u8, 151 + i as u8, 255];
            let frame = ImageFrame::from_bgra(
                side as u32,
                side as u32,
                pixel.repeat(side * side),
                Duration::ZERO,
            )
            .unwrap();
            Arc::new(RenderImage::from_frames([frame]))
        })
        .collect();
    let mut c = Criterion::default()
        .with_measurement(BenchMeasurement::from_env_or_exit())
        .without_plots()
        .sample_size(10)
        .warm_up_time(Duration::from_millis(if quick { 100 } else { 600 }))
        .measurement_time(Duration::from_millis(if quick { 200 } else { 1500 }));
    let name = format!("dot_cpu_gallery_{count}x{side}");
    let report = BenchReport::with_fps(120);
    let reference_digest = Cell::new(None);
    let mut timing_ns = Vec::new();
    c.bench_function(&name, |bencher| {
        let audit = Rc::new(Audit::default());
        let duplicate = audit.clone();
        let platform = bench_platform(
            Some(Box::new(move || {
                Ok(Some(Box::new(Observed {
                    actual: CpuHeadlessRenderer::new(),
                    audit: duplicate.clone(),
                })))
            })),
            Arc::new(NoopTextSystem),
        );
        let mut cx = BenchAppContext::new_with_platform_and_report(
            platform,
            Some("dot_cpu_gallery"),
            bencher,
            report.clone(),
        );
        let mut win = cx.add_empty_window();
        let scale = win.update(|w, _| w.scale_factor());
        win.simulate_resize(size(
            px((COLS * PITCH) as f32 / scale),
            px((count.div_ceil(COLS) * PITCH) as f32 / scale),
        ));
        cx.run_until_idle();
        audit.capture.set(true);
        let view = win.update(|w, app| {
            w.replace_root(app, |_, _| Gallery {
                images: images.clone(),
                offset: 0,
            })
        });
        cx.run_until_idle();
        let mut digests = Vec::new();
        for offset in [1, 2, 1] {
            win.update(|_, app| {
                view.update(app, |v, cx| {
                    v.offset = offset;
                    cx.notify();
                })
            });
            cx.run_until_idle();
            digests.push(audit.digest.get());
        }
        assert_ne!(digests[0], digests[1], "integer scroll must change pixels");
        assert_eq!(
            digests[0], digests[2],
            "returning to an offset must restore every pixel"
        );
        if let Some(old) = reference_digest.replace(Some([digests[0], digests[1]])) {
            assert_eq!(old, [digests[0], digests[1]]);
        }
        // Prove all thumbnails, not merely the source allocations, have been cached.
        assert_eq!(
            audit.latest_texture.get() - audit.initial_texture.get().unwrap(),
            count * SIDE * SIDE * 4
        );
        win.update(|w, _| {
            let sprites = &w.rendered_scene().polychrome_sprites;
            assert_eq!(sprites.len(), count);
            assert!(
                sprites
                    .iter()
                    .all(|s| s.tile.bounds.size.width.0 == side as i32)
            );
        });
        audit.capture.set(false);
        let before = audit.presented.get();
        let mut steps = 0;
        cx.bench_renderer(view, |v, _, cx| {
            assert!(
                audit.start.get().is_none(),
                "preceding update was not presented"
            );
            audit.start.set(Some(Instant::now()));
            steps += 1;
            v.offset = (v.offset + 1) % 8;
            cx.notify();
        });
        assert!(steps > 0 && audit.presented.get() >= before + steps);
        assert!(audit.start.get().is_none());
        assert_eq!(audit.samples.borrow().len(), steps);
        timing_ns.append(&mut audit.samples.borrow_mut());
        cx.teardown();
    });
    timing_ns.sort_unstable();
    let quantile = |percent: usize| timing_ns[(timing_ns.len() * percent).div_ceil(100) - 1];
    let [a, b] = reference_digest.get().unwrap();
    eprintln!(
        "DOT_FRAME tiles={count} source={side} frames={} p50_ns={} p95_ns={} checksums={a:016x}/{b:016x}",
        timing_ns.len(),
        quantile(50),
        quantile(95)
    );
    report.print(&name);
}
