//! Feather icons, drawn from their original geometry.
//!
//! The path and shape data below is copied verbatim from the Feather icon set
//! (https://feathericons.com, MIT licensed, © Cole Bemis), so the widget looks
//! exactly like the icon pack instead of an approximation of it.
//!
//! This module is pure geometry: it knows nothing about egui or Windows. The UI
//! strokes [`polylines`] with egui shapes; the tray adapter rasterizes the same
//! polylines into RGBA pixels.

mod path;

use std::sync::LazyLock;

pub use path::Point;

/// All Feather icons are drawn on a 24×24 grid.
pub const VIEWBOX: f32 = 24.0;
/// Feather's default stroke width, in view-box units.
pub const STROKE_WIDTH: f32 = 2.0;
/// Colour of the app icon: tray, window, and executable. Readable on both light
/// and dark taskbars.
pub const BRAND_COLOUR: [u8; 3] = [78, 130, 233];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Icon {
    /// `settings` — the gear.
    Settings,
    /// `x` — close.
    Close,
    /// `check` — save/confirm.
    Check,
    /// `power` — quit.
    Power,
    /// `log-in` — clock in.
    LogIn,
    /// `log-out` — clock out.
    LogOut,
    /// `clock` — app/tray icon.
    Clock,
}

impl Icon {
    pub const ALL: [Self; 7] = [
        Self::Settings,
        Self::Close,
        Self::Check,
        Self::Power,
        Self::LogIn,
        Self::LogOut,
        Self::Clock,
    ];

    fn index(self) -> usize {
        self as usize
    }

    fn shapes(self) -> &'static [Shape] {
        match self {
            Self::Settings => &[
                Shape::Circle([12.0, 12.0], 3.0),
                Shape::Path(
                    "M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z",
                ),
            ],
            Self::Close => &[
                Shape::Line([18.0, 6.0], [6.0, 18.0]),
                Shape::Line([6.0, 6.0], [18.0, 18.0]),
            ],
            Self::Check => &[Shape::Polyline(&[[20.0, 6.0], [9.0, 17.0], [4.0, 12.0]])],
            Self::Power => &[
                Shape::Path("M18.36 6.64a9 9 0 1 1-12.73 0"),
                Shape::Line([12.0, 2.0], [12.0, 12.0]),
            ],
            Self::LogIn => &[
                Shape::Path("M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"),
                Shape::Polyline(&[[10.0, 17.0], [15.0, 12.0], [10.0, 7.0]]),
                Shape::Line([15.0, 12.0], [3.0, 12.0]),
            ],
            Self::LogOut => &[
                Shape::Path("M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"),
                Shape::Polyline(&[[16.0, 17.0], [21.0, 12.0], [16.0, 7.0]]),
                Shape::Line([21.0, 12.0], [9.0, 12.0]),
            ],
            Self::Clock => &[
                Shape::Circle([12.0, 12.0], 10.0),
                Shape::Polyline(&[[12.0, 6.0], [12.0, 12.0], [16.0, 14.0]]),
            ],
        }
    }
}

/// One SVG element from the original file.
enum Shape {
    Path(&'static str),
    Circle(Point, f32),
    Line(Point, Point),
    Polyline(&'static [Point]),
}

impl Shape {
    fn to_polylines(&self) -> Vec<Vec<Point>> {
        match self {
            Self::Path(data) => path::parse(data).expect("built-in Feather path data is valid"),
            Self::Circle(center, radius) => vec![path::circle(*center, *radius)],
            Self::Line(from, to) => vec![vec![*from, *to]],
            Self::Polyline(points) => vec![points.to_vec()],
        }
    }
}

static POLYLINES: LazyLock<[Vec<Vec<Point>>; Icon::ALL.len()]> = LazyLock::new(|| {
    Icon::ALL.map(|icon| icon.shapes().iter().flat_map(Shape::to_polylines).collect())
});

/// Stroke geometry for `icon`, in view-box units.
pub fn polylines(icon: Icon) -> &'static [Vec<Point>] {
    &POLYLINES[icon.index()]
}

/// Rasterizes `icon` into RGBA pixels, stroke included, for OS surfaces such as
/// the tray icon and the window icon.
pub fn rasterize(icon: Icon, size: u32, color: [u8; 3]) -> Vec<u8> {
    let size = size.max(1);
    let scale = size as f32 / VIEWBOX;
    let half_stroke = STROKE_WIDTH / 2.0 * scale;
    // One pixel of feathering keeps the icon from looking like a polygon.
    let feather = 1.0;
    let geometry = polylines(icon);

    let mut pixels = vec![0u8; (size * size * 4) as usize];

    for y in 0..size {
        for x in 0..size {
            // Sample at the pixel centre.
            let sample = [x as f32 + 0.5, y as f32 + 0.5];
            let mut coverage: f32 = 0.0;

            for polyline in geometry {
                for pair in polyline.windows(2) {
                    let from = [pair[0][0] * scale, pair[0][1] * scale];
                    let to = [pair[1][0] * scale, pair[1][1] * scale];
                    let distance = distance_to_segment(sample, from, to);
                    let alpha = ((half_stroke + feather - distance) / feather).clamp(0.0, 1.0);
                    coverage = coverage.max(alpha);
                }
            }

            let index = ((y * size + x) * 4) as usize;
            pixels[index..index + 4].copy_from_slice(&[
                color[0],
                color[1],
                color[2],
                (coverage * 255.0).round() as u8,
            ]);
        }
    }

    pixels
}

fn distance_to_segment(point: Point, from: Point, to: Point) -> f32 {
    let segment = [to[0] - from[0], to[1] - from[1]];
    let length_sq = segment[0] * segment[0] + segment[1] * segment[1];
    if length_sq < f32::EPSILON {
        return distance(point, from);
    }

    let offset = [point[0] - from[0], point[1] - from[1]];
    let t = ((offset[0] * segment[0] + offset[1] * segment[1]) / length_sq).clamp(0.0, 1.0);
    distance(point, [from[0] + segment[0] * t, from[1] + segment[1] * t])
}

fn distance(a: Point, b: Point) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_parses_into_stroke_geometry() {
        for icon in Icon::ALL {
            let geometry = polylines(icon);
            assert!(!geometry.is_empty(), "{icon:?} has no geometry");
            for polyline in geometry {
                assert!(polyline.len() >= 2, "{icon:?} has a degenerate polyline");
            }
        }
    }

    #[test]
    fn geometry_stays_inside_the_view_box() {
        // A 2-unit stroke can bleed one unit over the edge of the 24×24 grid.
        for icon in Icon::ALL {
            for polyline in polylines(icon) {
                for point in polyline {
                    assert!(
                        point[0] > -1.5 && point[0] < VIEWBOX + 1.5,
                        "{icon:?} x={} is outside the view box",
                        point[0]
                    );
                    assert!(
                        point[1] > -1.5 && point[1] < VIEWBOX + 1.5,
                        "{icon:?} y={} is outside the view box",
                        point[1]
                    );
                }
            }
        }
    }

    #[test]
    fn gear_has_its_hub_and_teeth() {
        let gear = polylines(Icon::Settings);
        assert_eq!(gear.len(), 2, "a hub circle and one outline");

        let outline = &gear[1];
        assert!(
            outline.len() > 100,
            "the arc-heavy outline should be sampled finely, got {}",
            outline.len()
        );
    }

    #[test]
    fn rasterized_icons_are_visible_and_transparent_outside_the_stroke() {
        let size = 32;
        let pixels = rasterize(Icon::Clock, size, [255, 255, 255]);

        assert_eq!(pixels.len(), (size * size * 4) as usize);
        assert!(
            pixels.chunks(4).any(|pixel| pixel[3] > 200),
            "the stroke should have solid pixels"
        );
        assert!(
            pixels.chunks(4).any(|pixel| pixel[3] == 0),
            "the corners should be fully transparent"
        );
        assert_eq!(&pixels[..3], &[255, 255, 255], "colour is kept as given");
    }

    #[test]
    fn rasterization_scales_with_size() {
        let small = rasterize(Icon::Check, 8, [255, 255, 255]);
        let large = rasterize(Icon::Check, 32, [255, 255, 255]);
        assert_eq!(small.len(), 8 * 8 * 4);
        assert_eq!(large.len(), 32 * 32 * 4);

        let opaque = |pixels: &[u8]| pixels.chunks(4).filter(|pixel| pixel[3] > 0).count();
        assert!(opaque(&large) > opaque(&small) * 4);
    }
}
