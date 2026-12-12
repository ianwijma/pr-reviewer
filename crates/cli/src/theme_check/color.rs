//! Colour values of theme tokens: `#hex`, `rgb()`, `hsl()`, `light-dark()`, `color-mix()`, `var()`,
//! gradients (all stops) and `transparent`. Enough for the token blocks themes write.

use super::css::split_top;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

pub const WHITE: Rgba = Rgba {
    r: 255.0,
    g: 255.0,
    b: 255.0,
    a: 1.0,
};

impl Rgba {
    pub fn hex(&self) -> String {
        let c = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        if self.a < 1.0 {
            format!(
                "#{:02x}{:02x}{:02x} @{:.2}",
                c(self.r),
                c(self.g),
                c(self.b),
                self.a
            )
        } else {
            format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b))
        }
    }
}

/// `top` painted over `bottom`.
pub fn over(top: Rgba, bottom: Rgba) -> Rgba {
    let a = top.a + bottom.a * (1.0 - top.a);
    if a <= 0.0 {
        return Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
    }
    let m = |t: f64, b: f64| (t * top.a + b * bottom.a * (1.0 - top.a)) / a;
    Rgba {
        r: m(top.r, bottom.r),
        g: m(top.g, bottom.g),
        b: m(top.b, bottom.b),
        a,
    }
}

fn lum(c: &Rgba) -> f64 {
    let f = |v: f64| {
        let v = v / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}

/// WCAG contrast ratio of two opaque colours.
pub fn ratio(a: &Rgba, b: &Rgba) -> f64 {
    let (x, y) = (lum(a), lum(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

/// The tokens one scheme sees: raw value strings by `--name`.
pub struct Eval<'a> {
    pub vars: &'a HashMap<String, String>,
    pub dark: bool,
}

impl Eval<'_> {
    /// All colours an expression can paint (gradient stops each count; a solid colour is one).
    #[cfg(test)]
    pub fn paint(&self, expr: &str) -> Option<Vec<Rgba>> {
        self.paint_d(expr, 0)
    }

    pub fn token(&self, name: &str) -> Option<Vec<Rgba>> {
        self.paint_d(&format!("var(--{name})"), 0)
    }

    fn paint_d(&self, expr: &str, depth: u32) -> Option<Vec<Rgba>> {
        if depth > 24 {
            return None;
        }
        let e = expr.trim();
        if e.is_empty() {
            return None;
        }
        let layers = split_top(e, ',');
        if layers.len() > 1 {
            let mut all = Vec::new();
            for l in &layers {
                all.extend(self.paint_d(l, depth + 1)?);
            }
            return Some(all);
        }
        // `linear-gradient(...) #fff` or `var(--a) var(--b)`: layers painted over a base colour;
        // lengths, percentages and angles (stop positions) are not colours.
        let parts: Vec<String> = split_top(e, ' ')
            .into_iter()
            .filter(|p| !p.is_empty())
            .filter(|p| {
                !p.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '+' | '-'))
            })
            .collect();
        if parts.len() > 1 {
            let (base, tops) = parts.split_last()?;
            let base = self.paint_d(base, depth + 1)?;
            let mut out = Vec::new();
            for t in tops {
                for top in self.paint_d(t, depth + 1)? {
                    out.extend(base.iter().map(|b| over(top, *b)));
                }
            }
            return Some(out);
        }
        if parts.is_empty() {
            return None;
        }
        let e = parts[0].as_str();
        if let Some(h) = e.strip_prefix('#') {
            return parse_hex(h).map(|c| vec![c]);
        }
        let Some(p) = e.find('(') else {
            return named(e).map(|c| vec![c]);
        };
        if !e.ends_with(')') {
            return None;
        }
        let name = e[..p].trim().to_ascii_lowercase();
        let inner = &e[p + 1..e.len() - 1];
        match name.as_str() {
            "var" => {
                let (n, fb) = match inner.split_once(',') {
                    Some((n, fb)) => (n.trim(), Some(fb)),
                    None => (inner.trim(), None),
                };
                if let Some(c) = self.vars.get(n).and_then(|v| self.paint_d(v, depth + 1)) {
                    return Some(c);
                }
                fb.and_then(|f| self.paint_d(f, depth + 1))
            }
            "light-dark" => {
                let a = split_top(inner, ',');
                if a.len() != 2 {
                    return None;
                }
                self.paint_d(&a[usize::from(self.dark)], depth + 1)
            }
            "rgb" | "rgba" => parse_rgb(inner).map(|c| vec![c]),
            "hsl" | "hsla" => parse_hsl(inner).map(|c| vec![c]),
            "color-mix" => self.mix(inner, depth),
            n if n.contains("gradient") => {
                let mut out = Vec::new();
                for arg in split_top(inner, ',') {
                    // direction and shape arguments (`to bottom`, `180deg`) are not colours
                    if let Some(c) = self.paint_d(&arg, depth + 1) {
                        out.extend(c);
                    }
                }
                (!out.is_empty()).then_some(out)
            }
            _ => None,
        }
    }

    fn mix(&self, inner: &str, depth: u32) -> Option<Vec<Rgba>> {
        let args = split_top(inner, ',');
        if args.len() != 3 || !args[0].trim_start().starts_with("in ") {
            return None;
        }
        let part = |s: &str| -> (String, Option<f64>) {
            let s = s.trim();
            let pct = |t: &str| t.strip_suffix('%').and_then(|n| n.parse::<f64>().ok());
            if let Some((head, p)) = s.rsplit_once(' ').and_then(|(h, t)| Some((h, pct(t)?))) {
                return (head.to_string(), Some(p));
            }
            if let Some((tail, p)) = s.split_once(' ').and_then(|(h, t)| Some((t, pct(h)?))) {
                return (tail.to_string(), Some(p));
            }
            (s.to_string(), None)
        };
        let (c1, p1) = part(&args[1]);
        let (c2, p2) = part(&args[2]);
        let (p1, p2) = match (p1, p2) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) => (a, 100.0 - a),
            (None, Some(b)) => (100.0 - b, b),
            (None, None) => (50.0, 50.0),
        };
        let sum = p1 + p2;
        if sum <= 0.0 {
            return None;
        }
        let (w1, w2) = (p1 / sum, p2 / sum);
        let x = self.paint_d(&c1, depth + 1)?;
        let y = self.paint_d(&c2, depth + 1)?;
        let mut out = Vec::new();
        for a in &x {
            for b in &y {
                let alpha = a.a * w1 + b.a * w2;
                let m = |u: f64, v: f64| {
                    if alpha <= 0.0 {
                        0.0
                    } else {
                        (u * a.a * w1 + v * b.a * w2) / alpha
                    }
                };
                out.push(Rgba {
                    r: m(a.r, b.r),
                    g: m(a.g, b.g),
                    b: m(a.b, b.b),
                    a: alpha,
                });
            }
        }
        Some(out)
    }
}

fn parse_hex(h: &str) -> Option<Rgba> {
    let d: Vec<u32> = h.chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
    let (r, g, b, a) = match d.len() {
        3 => (d[0] * 17, d[1] * 17, d[2] * 17, 255),
        4 => (d[0] * 17, d[1] * 17, d[2] * 17, d[3] * 17),
        6 => (d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], 255),
        8 => (
            d[0] * 16 + d[1],
            d[2] * 16 + d[3],
            d[4] * 16 + d[5],
            d[6] * 16 + d[7],
        ),
        _ => return None,
    };
    Some(Rgba {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: a as f64 / 255.0,
    })
}

fn named(n: &str) -> Option<Rgba> {
    let (r, g, b, a) = match n.to_ascii_lowercase().as_str() {
        "transparent" => (0.0, 0.0, 0.0, 0.0),
        "white" => (255.0, 255.0, 255.0, 1.0),
        "black" => (0.0, 0.0, 0.0, 1.0),
        "red" => (255.0, 0.0, 0.0, 1.0),
        "silver" => (192.0, 192.0, 192.0, 1.0),
        "gray" | "grey" => (128.0, 128.0, 128.0, 1.0),
        "navy" => (0.0, 0.0, 128.0, 1.0),
        "teal" => (0.0, 128.0, 128.0, 1.0),
        "yellow" => (255.0, 255.0, 0.0, 1.0),
        "blue" => (0.0, 0.0, 255.0, 1.0),
        _ => return None,
    };
    Some(Rgba { r, g, b, a })
}

fn args_of(inner: &str) -> Vec<String> {
    inner
        .replace(['/', ','], " ")
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn num(s: &str, pct_scale: f64) -> Option<f64> {
    if let Some(p) = s.strip_suffix('%') {
        return p.parse::<f64>().ok().map(|v| v / 100.0 * pct_scale);
    }
    if s == "none" {
        return Some(0.0);
    }
    s.parse::<f64>().ok()
}

fn parse_rgb(inner: &str) -> Option<Rgba> {
    let a = args_of(inner);
    if a.len() < 3 || a.len() > 4 {
        return None;
    }
    let alpha = a.get(3).map_or(Some(1.0), |s| num(s, 1.0))?;
    Some(Rgba {
        r: num(&a[0], 255.0)?,
        g: num(&a[1], 255.0)?,
        b: num(&a[2], 255.0)?,
        a: alpha,
    })
}

fn parse_hsl(inner: &str) -> Option<Rgba> {
    let a = args_of(inner);
    if a.len() < 3 || a.len() > 4 {
        return None;
    }
    let h = a[0]
        .trim_end_matches("deg")
        .parse::<f64>()
        .ok()?
        .rem_euclid(360.0)
        / 360.0;
    let s = num(&a[1], 1.0)?;
    let l = num(&a[2], 1.0)?;
    let alpha = a.get(3).map_or(Some(1.0), |x| num(x, 1.0))?;
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let f = |mut t: f64| {
        t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        v * 255.0
    };
    Some(Rgba {
        r: f(h + 1.0 / 3.0),
        g: f(h),
        b: f(h - 1.0 / 3.0),
        a: alpha,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(vars: &[(&str, &str)], dark: bool) -> (HashMap<String, String>, bool) {
        (
            vars.iter()
                .map(|(k, v)| (format!("--{k}"), v.to_string()))
                .collect(),
            dark,
        )
    }

    #[test]
    fn light_dark_var_and_mix() {
        let (v, d) = ev(&[("a", "light-dark(#fff, #000)"), ("b", "var(--a)")], true);
        let e = Eval { vars: &v, dark: d };
        assert_eq!(e.token("b").unwrap()[0].hex(), "#000000");
        let m = e.paint("color-mix(in srgb, #ffffff 50%, #000000)").unwrap();
        assert_eq!(m[0].hex(), "#808080");
    }

    #[test]
    fn contrast_black_on_white_is_21() {
        let b = Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        assert!((ratio(&b, &WHITE) - 21.0).abs() < 1e-9);
    }

    #[test]
    fn gradient_stops_and_rgb_alpha() {
        let (v, d) = ev(&[], false);
        let e = Eval { vars: &v, dark: d };
        let g = e
            .paint("linear-gradient(180deg, #111 0%, rgb(10 20 30 / .5) 100%)")
            .unwrap();
        assert_eq!(g.len(), 2);
        assert!((g[1].a - 0.5).abs() < 1e-9);
    }
}
