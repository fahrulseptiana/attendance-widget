//! Reader for the SVG path subset used by Feather icons.
//!
//! Supported: `M/L/H/V/A/Z` in absolute and relative form (and the implicit
//! line-to after a move). Feather uses no Bézier curves, so `C/S/Q/T` are
//! reported as errors instead of being silently ignored.

use std::f32::consts::TAU;

pub type Point = [f32; 2];

/// Arc commands are quadratic rather than circular in general; Feather only uses
/// circular arcs, which is what this reader assumes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathError {
    /// Coordinates appeared before any command.
    MissingCommand,
    /// A coordinate could not be read as a number.
    BadNumber(String),
    /// A command outside the supported subset.
    UnsupportedCommand(char),
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingCommand => write!(f, "path data starts with a coordinate"),
            Self::BadNumber(text) => write!(f, "`{text}` is not a number"),
            Self::UnsupportedCommand(command) => write!(f, "unsupported path command `{command}`"),
        }
    }
}

impl std::error::Error for PathError {}

/// Parses `d` into a list of polylines, in the caller's coordinate space.
///
/// Closed sub-paths come back with the first point repeated at the end.
pub fn parse(data: &str) -> Result<Vec<Vec<Point>>, PathError> {
    let tokens = tokenize(data)?;
    let mut reader = Reader {
        tokens: &tokens,
        pos: 0,
    };

    let mut polylines: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let mut cursor: Point = [0.0, 0.0];
    let mut subpath_start: Point = [0.0, 0.0];
    let mut command: Option<char> = None;

    while let Some(token) = reader.peek() {
        if let Token::Command(letter) = token {
            reader.pos += 1;
            command = Some(letter);
        }

        let letter = command.ok_or(PathError::MissingCommand)?;
        let relative = letter.is_ascii_lowercase();

        match letter.to_ascii_uppercase() {
            'M' => {
                let target = reader.point(relative, cursor)?;
                finish(&mut polylines, &mut current);
                current.push(target);
                cursor = target;
                subpath_start = target;
                // Extra coordinate pairs after a move are implicit line-to's.
                command = Some(if relative { 'l' } else { 'L' });
            }
            'L' => {
                let target = reader.point(relative, cursor)?;
                current.push(target);
                cursor = target;
            }
            'H' => {
                let x = reader.number()?;
                cursor[0] = if relative { cursor[0] + x } else { x };
                current.push(cursor);
            }
            'V' => {
                let y = reader.number()?;
                cursor[1] = if relative { cursor[1] + y } else { y };
                current.push(cursor);
            }
            'A' => {
                let [rx, ry, rotation, large_arc, sweep, x, y] = reader.numbers::<7>()?;
                debug_assert!(
                    rotation.abs() < f32::EPSILON,
                    "Feather icons do not rotate arcs"
                );
                let target = if relative {
                    [cursor[0] + x, cursor[1] + y]
                } else {
                    [x, y]
                };
                current.extend(arc(cursor, rx, ry, large_arc != 0.0, sweep != 0.0, target));
                cursor = target;
            }
            'Z' => {
                if !current.is_empty() {
                    current.push(subpath_start);
                    finish(&mut polylines, &mut current);
                }
                cursor = subpath_start;
                command = None;
            }
            other => return Err(PathError::UnsupportedCommand(other)),
        }
    }

    finish(&mut polylines, &mut current);
    Ok(polylines)
}

/// Points along a circular arc, excluding the start and including the end.
fn arc(from: Point, rx: f32, ry: f32, large_arc: bool, sweep: bool, to: Point) -> Vec<Point> {
    let radius = rx.abs().max(ry.abs());
    let center_delta = [(from[0] - to[0]) / 2.0, (from[1] - to[1]) / 2.0];
    let distance_sq = center_delta[0] * center_delta[0] + center_delta[1] * center_delta[1];
    if radius < f32::EPSILON || distance_sq < f32::EPSILON {
        return vec![to];
    }

    // Radius too small to span the chord: SVG says to scale it up.
    let radius = radius.max(distance_sq.sqrt());
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let offset = sign
        * ((radius * radius - distance_sq) / distance_sq)
            .max(0.0)
            .sqrt();
    let center = [
        (from[0] + to[0]) / 2.0 + offset * center_delta[1],
        (from[1] + to[1]) / 2.0 - offset * center_delta[0],
    ];

    let start_angle = (from[1] - center[1]).atan2(from[0] - center[0]);
    let end_angle = (to[1] - center[1]).atan2(to[0] - center[0]);
    let mut delta = end_angle - start_angle;
    if sweep && delta < 0.0 {
        delta += TAU;
    } else if !sweep && delta > 0.0 {
        delta -= TAU;
    }

    // 16 segments per quarter circle is indistinguishable from smooth at icon sizes.
    let steps = ((delta.abs() / TAU) * 64.0).ceil().max(2.0) as usize;
    let mut points: Vec<Point> = (1..=steps)
        .map(|step| {
            let angle = start_angle + delta * step as f32 / steps as f32;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        })
        .collect();

    // Trigonometry does not land exactly on the requested point; the caller
    // expects the arc to end where the path says it ends.
    if let Some(last) = points.last_mut() {
        *last = to;
    }
    points
}

/// Samples a full circle as a closed polyline (for `<circle>` elements).
pub fn circle(center: Point, radius: f32) -> Vec<Point> {
    let steps = 64;
    let mut points: Vec<Point> = (0..steps)
        .map(|step| {
            let angle = TAU * step as f32 / steps as f32;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        })
        .collect();

    if let Some(first) = points.first().copied() {
        points.push(first);
    }
    points
}

fn finish(polylines: &mut Vec<Vec<Point>>, current: &mut Vec<Point>) {
    if current.len() > 1 {
        polylines.push(std::mem::take(current));
    } else {
        current.clear();
    }
}

/// Cursor over the token stream.
struct Reader<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn number(&mut self) -> Result<f32, PathError> {
        match self.peek() {
            Some(Token::Number(value)) => {
                self.pos += 1;
                Ok(value)
            }
            _ => Err(PathError::MissingCommand),
        }
    }

    fn point(&mut self, relative: bool, cursor: Point) -> Result<Point, PathError> {
        let [x, y] = self.numbers::<2>()?;
        Ok(if relative {
            [cursor[0] + x, cursor[1] + y]
        } else {
            [x, y]
        })
    }

    fn numbers<const N: usize>(&mut self) -> Result<[f32; N], PathError> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = self.number()?;
        }
        Ok(values)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Command(char),
    Number(f32),
}

fn tokenize(data: &str) -> Result<Vec<Token>, PathError> {
    let mut tokens = Vec::new();
    let mut rest = data.trim_start();

    while let Some(first) = rest.chars().next() {
        if first.is_whitespace() || first == ',' {
            rest = &rest[first.len_utf8()..];
            continue;
        }

        if first.is_ascii_alphabetic() {
            tokens.push(Token::Command(first));
            rest = &rest[first.len_utf8()..];
            continue;
        }

        let (number, consumed) = scan_number(rest)?;
        tokens.push(Token::Number(number));
        rest = &rest[consumed..];
    }

    Ok(tokens)
}

fn scan_number(text: &str) -> Result<(f32, usize), PathError> {
    let bytes = text.as_bytes();
    let mut end = 0;

    if matches!(bytes.first(), Some(b'-' | b'+')) {
        end += 1;
    }

    let mut digits = 0;
    while matches!(bytes.get(end), Some(b'0'..=b'9')) {
        end += 1;
        digits += 1;
    }

    if matches!(bytes.get(end), Some(b'.')) {
        end += 1;
        while matches!(bytes.get(end), Some(b'0'..=b'9')) {
            end += 1;
            digits += 1;
        }
    }

    if digits == 0 {
        let snippet: String = text.chars().take(8).collect();
        return Err(PathError::BadNumber(snippet));
    }

    text[..end]
        .parse::<f32>()
        .map(|value| (value, end))
        .map_err(|_| PathError::BadNumber(text[..end].to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(data: &str) -> Vec<Vec<Point>> {
        parse(data).expect("valid path")
    }

    #[test]
    fn absolute_lines() {
        assert_eq!(points("M2 2L4 6"), vec![vec![[2.0, 2.0], [4.0, 6.0]]]);
    }

    #[test]
    fn implicit_line_to_after_move() {
        assert_eq!(
            points("M0 0 10 0 10 10"),
            vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]]
        );
    }

    #[test]
    fn relative_move_and_line() {
        assert_eq!(points("m2 2 2 2"), vec![vec![[2.0, 2.0], [4.0, 4.0]]]);
    }

    #[test]
    fn horizontal_and_vertical_commands() {
        assert_eq!(
            points("M1 1H5V7"),
            vec![vec![[1.0, 1.0], [5.0, 1.0], [5.0, 7.0]]]
        );
        assert_eq!(
            points("M1 1h4v6"),
            vec![vec![[1.0, 1.0], [5.0, 1.0], [5.0, 7.0]]]
        );
    }

    #[test]
    fn close_repeats_the_first_point_and_starts_a_new_subpath() {
        let parsed = points("M0 0L1 0Z M5 5L6 5");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], vec![[0.0, 0.0], [1.0, 0.0], [0.0, 0.0]]);
        assert_eq!(parsed[1], vec![[5.0, 5.0], [6.0, 5.0]]);
    }

    #[test]
    fn numbers_may_omit_leading_zero_and_glue_signs() {
        assert_eq!(points("M1 1l.06.06"), vec![vec![[1.0, 1.0], [1.06, 1.06]]]);
        assert_eq!(points("M1 1l-1-2"), vec![vec![[1.0, 1.0], [0.0, -1.0]]]);
    }

    #[test]
    fn arcs_land_exactly_on_their_endpoints_at_a_constant_radius() {
        let parsed = points("M0 0A5 5 0 0 1 10 0");
        let arc = &parsed[0];
        assert_eq!(arc.first(), Some(&[0.0, 0.0]));
        assert_eq!(arc.last(), Some(&[10.0, 0.0]));
        for point in arc {
            let distance = ((point[0] - 5.0).powi(2) + point[1].powi(2)).sqrt();
            assert!(
                (distance - 5.0).abs() < 0.1,
                "{point:?} is not on the r=5 circle"
            );
        }
    }

    #[test]
    fn large_arc_flag_takes_the_long_way_round() {
        // A chord shorter than the diameter, so the two flags actually differ.
        let short = points("M0 0A5 5 0 0 1 6 0")[0].len();
        let long = points("M0 0A5 5 0 1 1 6 0")[0].len();
        assert!(long > short * 3 / 2, "expected a much longer arc");
    }

    #[test]
    fn rejects_unsupported_commands_and_dangling_coordinates() {
        assert_eq!(
            parse("M0 0C1 1 2 2 3 3"),
            Err(PathError::UnsupportedCommand('C'))
        );
        assert_eq!(parse("10 10"), Err(PathError::MissingCommand));
        assert_eq!(parse("M10"), Err(PathError::MissingCommand));
        assert!(matches!(parse("M. 2"), Err(PathError::BadNumber(_))));
    }

    #[test]
    fn circles_are_closed_rings() {
        let ring = circle([12.0, 12.0], 3.0);
        assert_eq!(ring.first(), ring.last());
        for point in ring {
            let distance = ((point[0] - 12.0).powi(2) + (point[1] - 12.0).powi(2)).sqrt();
            assert!((distance - 3.0).abs() < 0.05);
        }
    }
}
