//! The subset of SVG path data the icon set uses, turned into absolute drawing commands.
//!
//! Supported: `M L H V C A Z` in both cases, implicit command repetition, and the compact
//! number forms icon tools emit (`2-2`, `.01`, arc flags with no separator).

use crate::geom::{Point, Size};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCmd {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Arc { radii: Size, rotation: f32, large: bool, sweep: bool, to: Point },
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    /// A command letter outside the supported subset.
    Unsupported(char),
    /// A number was required at this byte offset.
    ExpectedNumber(usize),
    /// An arc flag must be `0` or `1`.
    ExpectedFlag(usize),
    /// Coordinates appeared before any command.
    MissingCommand,
}

pub fn parse_path(d: &str) -> Result<Vec<PathCmd>, PathError> {
    let mut lex = Lexer { bytes: d.as_bytes(), at: 0 };
    let mut pen = Pen::default();
    let mut out = Vec::new();
    let mut command = None;
    loop {
        lex.skip_separators();
        let Some(next) = lex.peek() else { break };
        if next.is_ascii_alphabetic() {
            lex.at += 1;
            command = Some(next);
        }
        let letter = command.ok_or(PathError::MissingCommand)?;
        out.push(pen.step(letter, &mut lex)?);
        // After a move-to, further coordinate pairs are line-tos.
        command = Some(match letter {
            b'M' => b'L',
            b'm' => b'l',
            other => other,
        });
    }
    Ok(out)
}

/// Current point and start of the open sub-path.
#[derive(Default)]
struct Pen {
    at: Point,
    start: Point,
}

impl Pen {
    fn step(&mut self, letter: u8, lex: &mut Lexer) -> Result<PathCmd, PathError> {
        let relative = letter.is_ascii_lowercase();
        let base = if relative { self.at } else { Point::default() };
        let cmd = match letter.to_ascii_uppercase() {
            b'M' => {
                let to = lex.point(base)?;
                self.start = to;
                PathCmd::Move(to)
            }
            b'L' => PathCmd::Line(lex.point(base)?),
            b'H' => PathCmd::Line(Point::new(base.x + lex.number()?, self.at.y)),
            b'V' => PathCmd::Line(Point::new(self.at.x, base.y + lex.number()?)),
            b'C' => PathCmd::Cubic(lex.point(base)?, lex.point(base)?, lex.point(base)?),
            b'A' => PathCmd::Arc {
                radii: Size::new(lex.number()?, lex.number()?),
                rotation: lex.number()?,
                large: lex.flag()?,
                sweep: lex.flag()?,
                to: lex.point(base)?,
            },
            b'Z' => PathCmd::Close,
            _ => return Err(PathError::Unsupported(char::from(letter))),
        };
        self.at = match cmd {
            PathCmd::Move(p) | PathCmd::Line(p) | PathCmd::Cubic(_, _, p) | PathCmd::Arc { to: p, .. } => p,
            PathCmd::Close => self.start,
        };
        Ok(cmd)
    }
}

struct Lexer<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Lexer<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn skip_separators(&mut self) {
        while self.peek().is_some_and(|b| b.is_ascii_whitespace() || b == b',') {
            self.at += 1;
        }
    }

    fn eat_digits(&mut self) -> usize {
        let from = self.at;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
        self.at - from
    }

    /// `[+-]digits[.digits]`; a second sign or dot starts the next number.
    fn number(&mut self) -> Result<f32, PathError> {
        self.skip_separators();
        let from = self.at;
        if matches!(self.peek(), Some(b'-' | b'+')) {
            self.at += 1;
        }
        let mut digits = self.eat_digits();
        if self.peek() == Some(b'.') {
            self.at += 1;
            digits += self.eat_digits();
        }
        if digits == 0 {
            return Err(PathError::ExpectedNumber(from));
        }
        std::str::from_utf8(&self.bytes[from..self.at]).ok().and_then(|text| text.parse().ok()).ok_or(PathError::ExpectedNumber(from))
    }

    /// Arc flags are single digits and may run straight into the next number.
    fn flag(&mut self) -> Result<bool, PathError> {
        self.skip_separators();
        let flag = match self.peek() {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return Err(PathError::ExpectedFlag(self.at)),
        };
        self.at += 1;
        Ok(flag)
    }

    fn point(&mut self, base: Point) -> Result<Point, PathError> {
        Ok(Point::new(base.x + self.number()?, base.y + self.number()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn relative_commands_accumulate_from_the_current_point() {
        let cmds = parse_path("M4 7h9l2 2v-3").expect("valid path");
        assert_eq!(
            cmds,
            vec![PathCmd::Move(p(4.0, 7.0)), PathCmd::Line(p(13.0, 7.0)), PathCmd::Line(p(15.0, 9.0)), PathCmd::Line(p(15.0, 6.0)),]
        );
    }

    #[test]
    fn absolute_horizontal_and_vertical_keep_the_other_coordinate() {
        let cmds = parse_path("M3 7H5V19").expect("valid path");
        assert_eq!(cmds[1], PathCmd::Line(p(5.0, 7.0)));
        assert_eq!(cmds[2], PathCmd::Line(p(5.0, 19.0)));
    }

    #[test]
    fn compact_numbers_split_at_signs_and_dots() {
        // Values are exact in binary so the sums compare without a tolerance.
        let cmds = parse_path("M15.5 10.5h.25l2-2.5l.5.5").expect("valid path");
        assert_eq!(cmds[1], PathCmd::Line(p(15.75, 10.5)));
        assert_eq!(cmds[2], PathCmd::Line(p(17.75, 8.0)));
        assert_eq!(cmds[3], PathCmd::Line(p(18.25, 8.5)));
    }

    #[test]
    fn arcs_carry_flags_and_a_relative_end_point() {
        let cmds = parse_path("M3 7a2 2 0 0 1 2-2").expect("valid path");
        assert_eq!(cmds[1], PathCmd::Arc { radii: Size::new(2.0, 2.0), rotation: 0.0, large: false, sweep: true, to: p(5.0, 5.0) });
    }

    #[test]
    fn arc_flags_may_touch_the_next_number() {
        let cmds = parse_path("M0 0a2.5 2.5 0 1 1-5 0").expect("valid path");
        assert!(matches!(cmds[1], PathCmd::Arc { large: true, sweep: true, to, .. } if to == p(-5.0, 0.0)));
        let glued = parse_path("M0 0a2 2 0 012-2").expect("valid path");
        assert!(matches!(glued[1], PathCmd::Arc { large: false, sweep: true, to, .. } if to == p(2.0, -2.0)));
    }

    #[test]
    fn coordinates_after_a_move_repeat_as_lines() {
        let cmds = parse_path("m1 1 2 2 3 3").expect("valid path");
        assert_eq!(cmds, vec![PathCmd::Move(p(1.0, 1.0)), PathCmd::Line(p(3.0, 3.0)), PathCmd::Line(p(6.0, 6.0))]);
    }

    #[test]
    fn close_returns_the_pen_to_the_sub_path_start() {
        let cmds = parse_path("M2 2h4zl1 1").expect("valid path");
        assert_eq!(cmds[2], PathCmd::Close);
        assert_eq!(cmds[3], PathCmd::Line(p(3.0, 3.0)));
    }

    #[test]
    fn relative_cubic_points_are_all_measured_from_the_start() {
        let cmds = parse_path("M12 3c2.5 2.75 2.5 15.25 0 18").expect("valid path");
        assert_eq!(cmds[1], PathCmd::Cubic(p(14.5, 5.75), p(14.5, 18.25), p(12.0, 21.0)));
    }

    #[test]
    fn malformed_input_is_reported_not_guessed() {
        assert_eq!(parse_path("5 5"), Err(PathError::MissingCommand));
        assert_eq!(parse_path("M5"), Err(PathError::ExpectedNumber(2)));
        assert_eq!(parse_path("M0 0q1 1 2 2"), Err(PathError::Unsupported('q')));
        assert_eq!(parse_path("M0 0a1 1 0 2 0 1 1"), Err(PathError::ExpectedFlag(11)));
    }
}
