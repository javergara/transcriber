//! Sums with colours: whether a text can be read, and what to do when it can't.
use gpui_kit::{Hsla, Rgba};

/// The contrast WCAG asks of text.
pub const TEXT: f32 = 4.5;
/// And of what isn't text, such as marks.
pub const MARK: f32 = 3.0;

fn luminance(c: Hsla) -> f32 {
    let c = Rgba::from(c);
    let part = |v: f32| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b)
}

/// WCAG's contrast ratio, from 1 to 21.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A colour that may let some through, as it looks over another.
pub fn over(top: Hsla, under: Hsla) -> Hsla {
    if top.a >= 1.0 {
        return top;
    }
    let (t, u, a) = (Rgba::from(top), Rgba::from(under), top.a);
    let mix = |t: f32, u: f32| t * a + u * (1.0 - a);
    Rgba { r: mix(t.r, u.r), g: mix(t.g, u.g), b: mix(t.b, u.b), a: 1.0 }.into()
}

fn least(c: Hsla, on: &[Hsla]) -> f32 {
    on.iter().map(|&b| contrast(c, b)).fold(f32::MAX, f32::min)
}

/// The colour, made as much lighter or darker as it takes to be read on all of those.
pub fn readable(c: Hsla, on: &[Hsla], ratio: f32) -> Hsla {
    let c = over(c, on[0]);
    if least(c, on) >= ratio {
        return c;
    }
    for step in 1..=100 {
        for l in [c.l + step as f32 / 100.0, c.l - step as f32 / 100.0] {
            let other = Hsla { l: l.clamp(0.0, 1.0), ..c };
            if least(other, on) >= ratio {
                return other;
            }
        }
    }
    // nothing reads on all of them: the best there is
    let (black, white) = (gpui_kit::black(), gpui_kit::white());
    if least(black, on) > least(white, on) { black } else { white }
}

pub fn hex(c: Hsla) -> String {
    let c = Rgba::from(c);
    let part = |v: f32| (v * 255.0).round() as u8;
    let text = format!("#{:02x}{:02x}{:02x}", part(c.r), part(c.g), part(c.b));
    if c.a < 1.0 { format!("{text}{:02x}", part(c.a)) } else { text }
}

#[cfg(test)]
mod tests {
    use super::{TEXT, contrast, hex, least, over, readable};
    use gpui_kit::{Hsla, black, rgb, white};

    #[test]
    fn unreadable_text_is_made_readable() {
        assert!((contrast(black(), white()) - 21.0).abs() < 0.01);
        let on: Vec<Hsla> = [0x1a1b26, 0x2c3045].map(|c| rgb(c).into()).to_vec();
        let faint: Hsla = rgb(0x565f89).into();
        assert!(least(faint, &on) < TEXT);
        let better = readable(faint, &on, TEXT);
        assert!(least(better, &on) >= TEXT && (better.h - faint.h).abs() < 0.01);
        let fine: Hsla = rgb(0xffffff).into();
        assert_eq!(readable(fine, &on, TEXT), fine); // what reads already isn't touched
        assert_eq!(hex(over(black().opacity(0.5), white())), "#808080");
    }
}
