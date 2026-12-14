//! Adapted from LarpCity 1.3.1 AMD (87f90178). Kestrel adds custom margins.
use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;
struct Layout {
    edge: f32,
    scale: f32,
    bottom: f32,
}

fn configured() -> &'static Layout {
    static SET: std::sync::OnceLock<Layout> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        let percent = |key: &str, fallback: u32| {
            std::env::var(key)
                .ok()
                .and_then(|v| v.trim_end_matches('%').parse::<u32>().ok())
                .unwrap_or(fallback) as f32
                / 100.
        };
        let placement = std::env::var("LARP_HUD_PLACEMENT").unwrap_or_default();
        let custom = placement == "custom";
        Layout {
            edge: match placement.as_str() {
                "screen edges" => 1.,
                "custom" => percent("KESTREL_HUD_EDGE", 100).min(1.),
                _ => 0.,
            },
            scale: percent("LARP_HUD_SCALE", 100).clamp(0.5, 1.5),
            bottom: if custom {
                percent("KESTREL_HUD_BOTTOM", 0).min(0.1)
            } else {
                0.
            },
        }
    })
}
pub(crate) fn active() -> bool {
    let Some(&(w, h)) = larp_core::NATIVE_OUTPUT.get() else {
        return false;
    };
    if h == 0 || w as u64 * 9 <= h as u64 * 16 {
        return false;
    }
    let c = configured();
    c.edge != 0. || c.scale != 1. || c.bottom != 0.
}
pub(crate) fn viewport(original: D3D12_VIEWPORT, minimap: bool) -> Option<D3D12_VIEWPORT> {
    let &(w, h) = larp_core::NATIVE_OUTPUT.get()?;
    Some(transform(original, minimap, w, h, configured()))
}
fn transform(
    original: D3D12_VIEWPORT,
    minimap: bool,
    w: u32,
    h: u32,
    c: &Layout,
) -> D3D12_VIEWPORT {
    let ratio = h as f32 * 16. / (w as f32 * 9.);
    let (edge, scale, bottom) = if minimap {
        (c.edge, c.scale, c.bottom)
    } else {
        (0., 1., 0.)
    };
    D3D12_VIEWPORT {
        TopLeftX: 1920. * (1. - ratio) * (1. - edge),
        TopLeftY: 2160. * (1. - scale - bottom),
        Width: 3840. * ratio * scale,
        Height: 2160. * scale,
        ..original
    }
}
#[test]
fn radar_only_margins() {
    for w in [3440, 5120] {
        let c = Layout {
            edge: 1.,
            scale: 0.75,
            bottom: 0.05,
        };
        let radar = transform(Default::default(), true, w, 1440, &c);
        let menu = transform(Default::default(), false, w, 1440, &c);
        assert_eq!(radar.TopLeftX, 0.);
        assert!((radar.TopLeftY + radar.Height - 2052.).abs() < 0.01);
        assert_eq!(menu.Height, 2160.);
        assert!(menu.TopLeftX > 0.);
        assert!((menu.TopLeftX * 2. + menu.Width - 3840.).abs() < 0.01);
    }
}
