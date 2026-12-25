//! Letters. Words are laid out once and then kept. Numbers are put together from their digits, each of
//! which gets the same room, so nothing moves while they change.

use lite_style::tokens::Letters;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::DirectWrite::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Middle,
    Right,
}

/// How words look: size, weight and where they stand in their place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type(pub f32, pub u16, pub Side);

pub const fn left(letters: Letters) -> Type {
    Type(letters.size, letters.weight, Side::Left)
}

pub const fn middle(letters: Letters) -> Type {
    Type(letters.size, letters.weight, Side::Middle)
}

pub const fn right(letters: Letters) -> Type {
    Type(letters.size, letters.weight, Side::Right)
}

/// A weight that stands for the font with the signs of Windows.
pub(crate) const SIGNS: u16 = 0;

/// After so many different words, the old ones are forgotten.
const MOST: usize = 400;

#[derive(Clone)]
pub(crate) struct Laid {
    pub(crate) layout: IDWriteTextLayout,
    pub(crate) wide: f32,
}

/// The glyphs of all letters that numbers are made of, in units of the size.
pub(crate) struct Face {
    pub(crate) face: IDWriteFontFace,
    glyphs: [u16; 256],
    wide: [f32; 256],
    /// How far a glyph stands from where its room begins: digits are in the middle of theirs.
    shift: [f32; 256],
    /// How high capital letters and digits are.
    pub(crate) high: f32,
}

impl Face {
    /// The glyph, its room, and where it stands in that.
    pub(crate) fn glyph(&self, letter: char) -> (u16, f32, f32) {
        let index = usize::try_from(u32::from(letter)).unwrap_or(0).min(255);
        (self.glyphs[index], self.wide[index], self.shift[index])
    }

    pub(crate) fn wide(&self, text: &str, size: f32) -> f32 {
        text.chars().map(|letter| self.glyph(letter).1).sum::<f32>() * size
    }
}

pub(crate) struct Book {
    write: IDWriteFactory,
    fonts: IDWriteFontCollection,
    figures: IDWriteTypography,
    formats: RefCell<HashMap<(u32, u16, Side, bool), IDWriteTextFormat>>,
    laid: RefCell<HashMap<u64, Laid>>,
    faces: RefCell<HashMap<(bool, u16), std::rc::Rc<Face>>>,
    /// Windows 11 has a font with a shape for small and one for large letters, and newer signs.
    variable: bool,
    fluent: bool,
}

/// Letters from this size on are for looking at more than for reading.
const LARGE: f32 = 20.0;

impl Book {
    pub(crate) fn new() -> Result<Self> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            write.GetSystemFontCollection(&mut fonts, false)?;
            let fonts = fonts.ok_or(E_FAIL)?;
            let has = |name| {
                let (mut index, mut there) = (0, false.into());
                let _ = fonts.FindFamilyName(name, &mut index, &mut there);
                there.as_bool()
            };
            let (variable, fluent) = (has(w!("Segoe UI Variable Text")), has(w!("Segoe Fluent Icons")));
            let figures = write.CreateTypography()?;
            figures.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            Ok(Self {
                write,
                fonts,
                figures,
                formats: RefCell::default(),
                laid: RefCell::default(),
                faces: RefCell::default(),
                variable,
                fluent,
            })
        }
    }

    fn family(&self, large: bool) -> PCWSTR {
        match (self.variable, large) {
            (false, _) => w!("Segoe UI"),
            (true, true) => w!("Segoe UI Variable Display"),
            (true, false) => w!("Segoe UI Variable Text"),
        }
    }

    fn format(&self, Type(size, weight, side): Type, wraps: bool) -> Result<IDWriteTextFormat> {
        let key = (size.to_bits(), weight, side, wraps);
        if let Some(format) = self.formats.borrow().get(&key) {
            return Ok(format.clone());
        }
        let format = unsafe {
            let name = match weight {
                SIGNS if self.fluent => w!("Segoe Fluent Icons"),
                SIGNS => w!("Segoe MDL2 Assets"),
                _ => self.family(size >= LARGE),
            };
            let weight = DWRITE_FONT_WEIGHT(i32::from(if weight == SIGNS { 400 } else { weight }));
            let format = self.write.CreateTextFormat(name, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
            format.SetTextAlignment(match side {
                Side::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Side::Middle => DWRITE_TEXT_ALIGNMENT_CENTER,
                Side::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            format.SetWordWrapping(if wraps { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            format.SetParagraphAlignment(if wraps { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            let dots = self.write.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            format
        };
        self.formats.borrow_mut().insert(key, format.clone());
        Ok(format)
    }

    pub(crate) fn lay(&self, text: &str, how: Type, (wide, high): (f32, f32), wraps: bool) -> Result<Laid> {
        let mut mix = DefaultHasher::new();
        (text, how.0.to_bits(), how.1, how.2, wide.to_bits(), high.to_bits(), wraps).hash(&mut mix);
        let key = mix.finish();
        if let Some(laid) = self.laid.borrow().get(&key) {
            return Ok(laid.clone());
        }
        let format = self.format(how, wraps)?;
        let letters: Vec<u16> = text.encode_utf16().collect();
        let laid = unsafe {
            let layout = self.write.CreateTextLayout(&letters, &format, wide.max(0.0), high.max(0.0))?;
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: letters.len() as u32 };
            layout.SetTypography(&self.figures, all)?;
            let mut about = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut about)?;
            Laid { layout, wide: about.widthIncludingTrailingWhitespace }
        };
        let mut known = self.laid.borrow_mut();
        if known.len() >= MOST {
            known.clear();
        }
        known.insert(key, laid.clone());
        Ok(laid)
    }

    pub(crate) fn face(&self, size: f32, weight: u16) -> Result<std::rc::Rc<Face>> {
        let key = (size >= LARGE, weight);
        if let Some(face) = self.faces.borrow().get(&key) {
            return Ok(face.clone());
        }
        let face = unsafe {
            let (mut index, mut there) = (0, false.into());
            self.fonts.FindFamilyName(self.family(key.0), &mut index, &mut there)?;
            let weight = DWRITE_FONT_WEIGHT(i32::from(weight));
            let family = self.fonts.GetFontFamily(index)?;
            let face = family.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?.CreateFontFace()?;
            let codes: [u32; 256] = std::array::from_fn(|index| index as u32);
            let (mut glyphs, mut about) = ([0u16; 256], [DWRITE_GLYPH_METRICS::default(); 256]);
            face.GetGlyphIndices(codes.as_ptr(), 256, glyphs.as_mut_ptr())?;
            face.GetDesignGlyphMetrics(glyphs.as_ptr(), 256, about.as_mut_ptr(), false)?;
            let mut font = DWRITE_FONT_METRICS::default();
            face.GetMetrics(&mut font);
            let unit = f32::from(font.designUnitsPerEm);
            let mut wide = about.map(|glyph| glyph.advanceWidth as f32 / unit);
            // What is seen of a digit goes to the middle of a room that is as wide as the widest one.
            let digit = wide[0x30..0x3A].iter().copied().fold(0.0, f32::max);
            let mut shift = [0.0; 256];
            for index in 0x30..0x3A {
                let (before, after) = (about[index].leftSideBearing as f32 / unit, about[index].rightSideBearing as f32 / unit);
                let seen = wide[index] - before - after;
                (shift[index], wide[index]) = ((digit - seen) / 2.0 - before, digit);
            }
            std::rc::Rc::new(Face { face: face.cast()?, glyphs, wide, shift, high: f32::from(font.capHeight) / unit })
        };
        self.faces.borrow_mut().insert(key, face.clone());
        Ok(face)
    }

    #[cfg(test)]
    pub(crate) fn known(&self) -> usize {
        self.laid.borrow().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_words_are_laid_out_once() {
        let book = Book::new().unwrap();
        let how = Type(14.0, 400, Side::Left);
        let one = book.lay("Memory", how, (100.0, 20.0), false).unwrap();
        let two = book.lay("Memory", how, (100.0, 20.0), false).unwrap();
        assert_eq!((one.layout, book.known()), (two.layout, 1));
        book.lay("Memory", Type(15.0, 400, Side::Left), (100.0, 20.0), false).unwrap();
        assert_eq!(book.known(), 2);
        for number in 0..2 * MOST {
            book.lay(&number.to_string(), how, (100.0, 20.0), false).unwrap();
        }
        assert!(book.known() <= MOST);
    }

    #[test]
    fn every_digit_takes_the_same_room() {
        let book = Book::new().unwrap();
        for (size, weight) in [(12.0, 400), (12.0, 600), (28.0, 600)] {
            let face = book.face(size, weight).unwrap();
            let wide = face.wide("0", size);
            assert!(wide > size * 0.3 && ('1'..='9').all(|digit| face.glyph(digit).1 * size == wide));
            assert!((0.5..0.9).contains(&face.high) && face.glyph('%').0 != 0 && face.glyph('°').0 != 0);
        }
    }
}
