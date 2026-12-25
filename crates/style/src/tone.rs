//! Colours the way eyes see them: how light, how strong, and which one. Steps of the same size look the
//! same size, so one colour can be made into a whole family that belongs together.
//!
//! The numbers are those of OKLab by Björn Ottosson.

/// Red, green and blue, each from 0 to 1.
pub type Rgb = [f32; 3];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tone {
    /// 0 is black, 1 is white.
    pub light: f32,
    /// 0 is grey. The strongest colours of a screen have about 0.3.
    pub strong: f32,
    /// In degrees.
    pub hue: f32,
}

/// Light as a screen gives it, out of the number for it.
fn linear(part: f32) -> f32 {
    if part <= 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
}

fn number(light: f32) -> f32 {
    if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

fn times(matrix: &[[f32; 3]; 3], by: Rgb) -> Rgb {
    matrix.map(|row| row[0] * by[0] + row[1] * by[1] + row[2] * by[2])
}

/// How light, and two axes of colour.
fn lab(rgb: Rgb) -> Rgb {
    const EYES: [[f32; 3]; 3] =
        [[0.412_221_46, 0.536_332_55, 0.051_445_995], [0.211_903_5, 0.680_699_5, 0.107_396_96], [0.088_302_46, 0.281_718_85, 0.629_978_7]];
    const AXES: [[f32; 3]; 3] =
        [[0.210_454_26, 0.793_617_8, -0.004_072_047], [1.977_998_5, -2.428_592_2, 0.450_593_7], [0.025_904_037, 0.782_771_77, -0.808_675_77]];
    times(&AXES, times(&EYES, rgb.map(linear)).map(f32::cbrt))
}

fn from_lab(lab: Rgb) -> Rgb {
    const EYES: [[f32; 3]; 3] = [[1.0, 0.396_337_78, 0.215_803_76], [1.0, -0.105_561_346, -0.063_854_17], [1.0, -0.089_484_18, -1.291_485_5]];
    const SCREEN: [[f32; 3]; 3] =
        [[4.076_741_7, -3.307_711_6, 0.230_969_94], [-1.268_438, 2.609_757_4, -0.341_319_4], [-0.004_196_086_3, -0.703_418_6, 1.707_614_7]];
    times(&SCREEN, times(&EYES, lab).map(|part| part * part * part))
}

impl Tone {
    pub const fn new(light: f32, strong: f32, hue: f32) -> Self {
        Self { light, strong, hue }
    }

    pub fn of(rgb: Rgb) -> Self {
        let [light, a, b] = lab(rgb);
        Self { light, strong: a.hypot(b), hue: b.atan2(a).to_degrees().rem_euclid(360.0) }
    }

    /// The same colour somewhere else between black and white.
    pub fn at(self, light: f32) -> Self {
        Self { light, ..self }
    }

    pub fn turned(self, degrees: f32) -> Self {
        Self { hue: (self.hue + degrees).rem_euclid(360.0), ..self }
    }

    /// At most as strong as this.
    pub fn calmer(self, most: f32) -> Self {
        Self { strong: self.strong.min(most), ..self }
    }

    /// Screens cannot show every colour. One that is too strong becomes weaker, but stays as light and
    /// of the same kind.
    pub fn rgb(self) -> Rgb {
        let (sin, cos) = self.hue.to_radians().sin_cos();
        let with = |strong: f32| from_lab([self.light, strong * cos, strong * sin]);
        let fits = |rgb: &Rgb| rgb.iter().all(|part| (-0.0005..=1.0005).contains(part));
        let mut best = with(self.strong);
        if !fits(&best) {
            let (mut low, mut high) = (0.0, self.strong);
            for _ in 0..14 {
                let middle = (low + high) / 2.0;
                if fits(&with(middle)) { low = middle } else { high = middle }
            }
            best = with(low);
        }
        best.map(|part| number(part.clamp(0.0, 1.0)))
    }
}

/// How bright a colour is to the rules for readable text.
pub fn bright(rgb: Rgb) -> f32 {
    let [r, g, b] = rgb.map(linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// From 1 for the same to 21 for black on white. Text needs 4.5, large text 3.
pub fn contrast(one: Rgb, other: Rgb) -> f32 {
    let (one, other) = (bright(one) + 0.05, bright(other) + 0.05);
    one.max(other) / one.min(other)
}

/// What a picture looks like at a glance.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mood {
    /// The colour that stands out, if there is one. Greys do not count.
    pub colour: Option<Tone>,
    /// How light it is on the whole.
    pub light: f32,
}

/// Looks at the pixels of a small picture, in the order blue, green, red, and something fourth.
pub fn mood(pixels: &[u8]) -> Mood {
    const PARTS: usize = 36;
    let tones: Vec<Tone> = pixels.chunks_exact(4).map(|pixel| Tone::of([pixel[2], pixel[1], pixel[0]].map(|part| f32::from(part) / 255.0))).collect();
    if tones.is_empty() {
        return Mood::default();
    }
    let light = tones.iter().map(|tone| tone.light).sum::<f32>() / tones.len() as f32;
    // Strong colours count more than pale ones, and neither do nearly black ones say much.
    let weight = |tone: &Tone| (tone.strong - 0.025).max(0.0) * (tone.light * 2.5).min(1.0);
    let mut wheel = [0.0f32; PARTS];
    for tone in &tones {
        wheel[(tone.hue / 360.0 * PARTS as f32) as usize % PARTS] += weight(tone);
    }
    // A colour of a picture is never exactly one: those next to it help it.
    let around = |index: usize| {
        [(PARTS - 2, 0.35), (PARTS - 1, 0.8), (0, 1.0), (1, 0.8), (2, 0.35)].iter().map(|(by, share)| wheel[(index + by) % PARTS] * share).sum::<f32>()
    };
    let best = (0..PARTS).max_by(|one, other| around(*one).total_cmp(&around(*other))).unwrap_or(0);
    if around(best) < 0.002 * tones.len() as f32 {
        return Mood { colour: None, light };
    }
    let middle = (best as f32 + 0.5) * 360.0 / PARTS as f32;
    let (mut all, mut turn, mut strong, mut lit) = (0.0, 0.0, 0.0, 0.0);
    for tone in &tones {
        let by = (tone.hue - middle + 540.0).rem_euclid(360.0) - 180.0;
        if by.abs() <= 28.0 {
            let weight = weight(tone);
            (all, turn, strong, lit) = (all + weight, turn + weight * by, strong + weight * tone.strong, lit + weight * tone.light);
        }
    }
    let all = all.max(f32::EPSILON);
    Mood { colour: Some(Tone::new(lit / all, strong / all, (middle + turn / all).rem_euclid(360.0))), light }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(parts: &[([u8; 3], usize)]) -> Vec<u8> {
        parts.iter().flat_map(|([r, g, b], count)| [*b, *g, *r, 255].repeat(*count)).collect()
    }

    #[test]
    fn colours_come_back_as_they_were() {
        for rgb in [[0.0; 3], [1.0; 3], [1.0, 0.0, 0.0], [0.2, 0.5, 0.9], [0.5, 0.5, 0.5]] {
            let back = Tone::of(rgb).rgb();
            assert!(rgb.iter().zip(back).all(|(one, other)| (one - other).abs() < 0.004), "{rgb:?} became {back:?}");
        }
        assert!((Tone::of([1.0; 3]).light - 1.0).abs() < 0.001 && Tone::of([0.5; 3]).strong < 0.001);
    }

    #[test]
    fn what_a_screen_cannot_show_stays_the_same_kind_of_colour() {
        for hue in (0..360).step_by(15) {
            let wanted = Tone::new(0.8, 0.4, hue as f32);
            let shown = Tone::of(wanted.rgb());
            let by = (shown.hue - wanted.hue + 540.0).rem_euclid(360.0) - 180.0;
            assert!(by.abs() < 2.0 && (shown.light - 0.8).abs() < 0.01, "{wanted:?} became {shown:?}");
        }
    }

    #[test]
    fn the_colour_that_stands_out_is_found() {
        let blue = Tone::of([0.1, 0.3, 0.9]).hue;
        let mood = mood(&picture(&[([90, 90, 90], 500), ([26, 77, 230], 120), ([200, 60, 40], 20)]));
        assert!((mood.colour.unwrap().hue - blue).abs() < 3.0, "{mood:?}");
        // Red is at both ends of the wheel.
        let red = super::mood(&picture(&[([230, 20, 60], 50), ([230, 30, 20], 50)])).colour.unwrap();
        assert!(!(45.0..355.0).contains(&red.hue), "{red:?}");
    }

    #[test]
    fn greys_have_no_colour() {
        assert_eq!(mood(&picture(&[([200, 200, 200], 90), ([30, 30, 30], 90)])).colour, None);
        assert_eq!(mood(&[]), Mood::default());
        let one_dot = mood(&picture(&[([120, 120, 120], 3000), ([255, 0, 0], 3)]));
        assert_eq!(one_dot.colour, None);
    }

    #[test]
    fn black_on_white_is_easy_to_read() {
        assert!((contrast([0.0; 3], [1.0; 3]) - 21.0).abs() < 0.01);
        assert!((contrast([0.4; 3], [0.4; 3]) - 1.0).abs() < 0.001);
    }
}
