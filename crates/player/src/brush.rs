//! Draws a picture into a window, scaled, turned, and in the colours the user wants.
//!
//! Graphics chips have a "video processor" for that, but with some it is only a costly program for
//! their 3D part. Two looks into a texture and one matrix are less work on all of them.

use crate::place::{part, place, Part};
use crate::play::Target;
use crate::video::About;
use lite_core::settings::Picture as Colours;
use windows::core::Result;
use windows::Win32::Foundation::FALSE;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::*;

/// How a video says brightness and colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Coding {
    /// Red, green and blue, as in pictures.
    #[default]
    Plain,
    /// BT.601, from the time of television.
    Old,
    /// BT.709.
    Usual,
    /// BT.2020.
    Wide,
}

/// Three lines of a matrix with four columns; the last one is added.
type Mix = [[f32; 4]; 3];

fn chain(last: &Mix, first: &Mix) -> Mix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let sum: f32 = (0..3).map(|index| last[row][index] * first[index][column]).sum();
            if column == 3 { sum + last[row][3] } else { sum }
        })
    })
}

/// The parts of red and blue in the brightness.
fn weights(coding: Coding) -> (f32, f32) {
    match coding {
        Coding::Old => (0.299, 0.114),
        Coding::Usual | Coding::Plain => (0.2126, 0.0722),
        Coding::Wide => (0.2627, 0.0593),
    }
}

/// Red, green and blue out of brightness (0 to 1) and two colours (-0.5 to 0.5).
fn to_red_green_blue(coding: Coding) -> Mix {
    let (red, blue) = weights(coding);
    let green = 1.0 - red - blue;
    let (r, b) = (2.0 * (1.0 - red), 2.0 * (1.0 - blue));
    [[1.0, 0.0, r, 0.0], [1.0, -b * blue / green, -r * red / green, 0.0], [1.0, b, 0.0, 0.0]]
}

fn from_texture(coding: Coding, whole_range: bool) -> Mix {
    if coding == Coding::Plain {
        let (red, blue) = weights(coding);
        let green = 1.0 - red - blue;
        let (r, b) = (0.5 / (1.0 - red), 0.5 / (1.0 - blue));
        return [[red, green, blue, 0.0], [-red * b, -green * b, 0.5, 0.0], [0.5, -green * r, -blue * r, 0.0]];
    }
    // Most videos leave room below black and above white.
    let ((low, bright), colour) = if whole_range { ((0.0, 1.0), 1.0) } else { ((16.0 / 255.0, 255.0 / 219.0), 255.0 / 224.0) };
    let middle = -128.0 / 255.0 * colour;
    [[bright, 0.0, 0.0, -low * bright], [0.0, colour, 0.0, middle], [0.0, 0.0, colour, middle]]
}

/// What the user has changed, on brightness and colours.
fn changed(colours: &Colours) -> Mix {
    let part = |value: u16| f32::from(value) / 100.0;
    let (contrast, light) = (part(colours.contrast), (part(colours.brightness) - 1.0) / 2.0);
    let strong = contrast * part(colours.saturation);
    let (sine, cosine) = f32::from(colours.hue).to_radians().sin_cos();
    [
        [contrast, 0.0, 0.0, 0.5 - 0.5 * contrast + light],
        [0.0, cosine * strong, -sine * strong, 0.0],
        [0.0, sine * strong, cosine * strong, 0.0],
    ]
}

fn mix(about: &About, colours: &Colours) -> Mix {
    if about.coding == Coding::Plain && *colours == Colours::default() {
        // Exactly the same numbers come out.
        return [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
    }
    let bright = from_texture(about.coding, about.whole_range);
    chain(&to_red_green_blue(about.coding), &chain(&changed(colours), &bright))
}

/// As it is in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Numbers {
    start: [f32; 4],
    across: [f32; 4],
    down: [f32; 4],
    /// The columns of the matrix, since it is less work that way around.
    mix: [[f32; 4]; 4],
}

/// From where to where one direction of the picture is read: `from` to `to`, as pixels of the texture.
/// Next to a pixel at the end is something that does not belong to the picture, and drawing would mix
/// it in. So the ends go inside a little, by far less than anybody can see. `room` is how far the
/// middle of the last pixel on the screen has to be from the end, and `count` how many there are.
fn inside(from: f32, to: f32, count: f32, room: f32) -> (f32, f32) {
    let (long, way) = ((to - from).abs(), (to - from).signum());
    let step = long / count.max(1.0);
    let short = (room - step / 2.0).clamp(0.0, long / 2.0) * way;
    (from + short, to - short)
}

/// Where in a texture is what is seen. `seen` is in the picture as it stands upright, and `shown` is
/// how large it is on the screen.
fn numbers(seen: Part, shown: (i32, i32), about: &About, texture: (u32, u32), mix: Mix) -> Numbers {
    let sideways = about.turns % 2 == 1;
    let size = [about.size.0 as f32, about.size.1 as f32];
    let upright = if sideways { [size[1], size[0]] } else { size };
    let area = [seen.left, seen.top, seen.right, seen.bottom].map(|side| side as f32);
    // Which way right and down are in the file. A direction that goes back begins at the end.
    let (right_is, right_back, down_back) = match about.turns {
        0 => (0, false, false),
        1 => (1, true, false),
        2 => (0, true, true),
        _ => (1, false, true),
    };
    let ends = |least: f32, most: f32, whole: f32, back: bool| if back { (whole - least, whole - most) } else { (least, most) };
    let across = ends(area[0], area[2], upright[0], right_back);
    let down = ends(area[1], area[3], upright[1], down_back);
    let (mut start, mut right, mut below) = ([0.0; 4], [0.0; 4], [0.0; 4]);
    // The colours of a video are half as fine, so they need twice the room.
    for (plane, room) in [(0, 0.5), (2, 1.0)] {
        let lines = [(right_is, across, shown.0, &mut right), (1 - right_is, down, shown.1, &mut below)];
        for (axis, (from, to), count, way) in lines {
            let (from, to) = inside(from, to, count as f32, room);
            // Textures of videos are often a little larger than the picture in them.
            let whole = [texture.0, texture.1][axis] as f32;
            start[plane + axis] = from / whole;
            way[plane + axis] = (to - from) / whole;
        }
    }
    let mix = std::array::from_fn(|column| [mix[0][column], mix[1][column], mix[2][column], 0.0]);
    Numbers { start, across: right, down: below, mix }
}

/// The programs, once for a graphics chip.
pub(crate) struct Brush {
    corner: ID3D11VertexShader,
    video: ID3D11PixelShader,
    still: ID3D11PixelShader,
    soft: ID3D11SamplerState,
}

/// All about one window and pictures of one size.
pub(crate) struct Stroke {
    numbers: ID3D11Buffer,
    shown: D3D11_VIEWPORT,
    /// There are bars at the sides.
    bars: bool,
    plain: bool,
}

fn made<T>(thing: Option<T>) -> T {
    thing.expect("something, as there was no error")
}

impl Brush {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        let (mut corner, mut video, mut still, mut soft) = (None, None, None, None);
        let about = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        unsafe {
            device.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/corner")), None, Some(&mut corner))?;
            device.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/video")), None, Some(&mut video))?;
            device.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/still")), None, Some(&mut still))?;
            device.CreateSamplerState(&about, Some(&mut soft))?;
        }
        Ok(Self { corner: made(corner), video: made(video), still: made(still), soft: made(soft) })
    }

    pub(crate) fn stroke(&self, device: &ID3D11Device, about: &About, texture: (u32, u32), target: &Target, colours: &Colours) -> Result<Stroke> {
        // Seen from the screen, a picture lying on its side is as wide as it is high.
        let upright = if about.turns % 2 == 1 { (about.size.1, about.size.0) } else { about.size };
        let (seen, shown) = match target.within {
            None => place(target.fit, upright, target.size),
            Some((whole, at)) => {
                let (seen, shown) = place(target.fit, upright, whole);
                // A screen that has nothing of the picture only has bars.
                let nothing = Part { left: 0, top: 0, right: 0, bottom: 0 };
                part(seen, shown, at, target.size).unwrap_or((nothing, nothing))
            }
        };
        let on_screen = (shown.right - shown.left, shown.bottom - shown.top);
        let numbers = numbers(seen, on_screen, about, texture, mix(about, colours));
        let kind = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<Numbers>() as u32,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA { pSysMem: (&raw const numbers).cast(), ..Default::default() };
        let mut buffer = None;
        unsafe { device.CreateBuffer(&kind, Some(&data), Some(&mut buffer)) }?;
        let whole = Part { left: 0, top: 0, right: target.size.0 as i32, bottom: target.size.1 as i32 };
        let shown_as = D3D11_VIEWPORT {
            TopLeftX: shown.left as f32,
            TopLeftY: shown.top as f32,
            Width: (shown.right - shown.left) as f32,
            Height: (shown.bottom - shown.top) as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        Ok(Stroke { numbers: made(buffer), shown: shown_as, bars: shown != whole, plain: about.coding == Coding::Plain })
    }

    /// Draws a picture of which these are the views.
    pub(crate) fn draw(&self, context: &ID3D11DeviceContext, stroke: &Stroke, views: &[Option<ID3D11ShaderResourceView>; 2], out: &ID3D11RenderTargetView) {
        let numbers = [Some(stroke.numbers.clone())];
        unsafe {
            if stroke.bars {
                context.ClearRenderTargetView(out, &[0.0, 0.0, 0.0, 1.0]);
            }
            if stroke.shown.Width < 1.0 || stroke.shown.Height < 1.0 {
                return;
            }
            context.OMSetRenderTargets(Some(&[Some(out.clone())]), None);
            context.RSSetViewports(Some(&[stroke.shown]));
            context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.corner, None);
            context.VSSetConstantBuffers(0, Some(&numbers));
            context.PSSetShader(if stroke.plain { &self.still } else { &self.video }, None);
            context.PSSetConstantBuffers(0, Some(&numbers));
            context.PSSetSamplers(0, Some(&[Some(self.soft.clone())]));
            context.PSSetShaderResources(0, Some(views));
            context.Draw(3, 0);
            // The decoder cannot write into a texture that is still looked at.
            context.PSSetShaderResources(0, Some(&[None, None]));
            // And a window cannot change its size while it is still drawn into.
            context.OMSetRenderTargets(None, None);
        }
    }
}

/// Lets nobody else use the chip meanwhile: the decoder works on it from threads of its own.
pub(crate) struct Alone<'a>(&'a ID3D11Multithread);

impl<'a> Alone<'a> {
    pub(crate) fn with(lock: &'a ID3D11Multithread) -> Self {
        debug_assert_ne!(unsafe { lock.GetMultithreadProtected() }, FALSE);
        unsafe { lock.Enter() };
        Self(lock)
    }
}

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        unsafe { self.0.Leave() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn see(mix: &Mix, value: [f32; 3]) -> [i32; 3] {
        std::array::from_fn(|row| {
            let sum = mix[row][0] * value[0] + mix[row][1] * value[1] + mix[row][2] * value[2] + mix[row][3];
            (sum * 255.0).round() as i32
        })
    }

    fn about(coding: Coding, whole_range: bool) -> About {
        About { size: (1920, 1080), turns: 0, per_second: 30.0, coding, whole_range }
    }

    #[test]
    fn colours_come_out_as_the_standards_say() {
        let of = |bytes: [f32; 3]| bytes.map(|byte| byte / 255.0);
        let usual = mix(&about(Coding::Usual, false), &Colours::default());
        assert_eq!((see(&usual, of([16.0, 128.0, 128.0])), see(&usual, of([235.0, 128.0, 128.0]))), ([0; 3], [255; 3]));
        // Pure red in BT.709 and in BT.601.
        assert!(see(&usual, of([63.0, 102.0, 240.0])).iter().zip([255, 0, 0]).all(|(one, other)| (one - other).abs() <= 2));
        let old = mix(&about(Coding::Old, false), &Colours::default());
        assert!(see(&old, of([81.0, 90.0, 240.0])).iter().zip([255, 0, 0]).all(|(one, other)| (one - other).abs() <= 2));
        let whole = mix(&about(Coding::Usual, true), &Colours::default());
        assert_eq!((see(&whole, of([0.0, 128.0, 128.0])), see(&whole, of([255.0, 128.0, 128.0]))), ([0; 3], [255; 3]));
    }

    #[test]
    fn changes_do_what_they_are_called() {
        let with = |change: fn(&mut Colours)| {
            let mut colours = Colours::default();
            change(&mut colours);
            mix(&about(Coding::Plain, false), &colours)
        };
        let orange = [1.0, 0.5, 0.0];
        assert_eq!(see(&with(|_| {}), orange), [255, 128, 0]);
        let [red, green, blue] = see(&with(|colours| colours.saturation = 0), orange);
        assert!(red == green && green == blue);
        assert_eq!(see(&with(|colours| colours.contrast = 0), orange), [128, 128, 128]);
        assert_eq!(see(&with(|colours| colours.brightness = 120), [0.5; 3]), [153, 153, 153]);
        // Grey has no colour that could be turned.
        assert_eq!(see(&with(|colours| colours.hue = 90), [0.5; 3]), [128, 128, 128]);
        // Nearly nothing changed is nearly the same picture.
        assert!(see(&with(|colours| colours.saturation = 101), orange).iter().zip([255, 128, 0]).all(|(one, other)| (one - other).abs() <= 2));
    }

    fn near(one: &[f32], other: &[f32]) -> bool {
        one.iter().zip(other).all(|(one, other)| (one - other).abs() < 1e-5)
    }

    #[test]
    fn a_picture_on_its_side_is_put_upright() {
        // 200 wide and 100 high in the file, a quarter to the right: 100 wide and 200 high.
        let of = |turns, seen: Part| {
            let about = About { size: (200, 100), turns, ..about(Coding::Plain, false) };
            numbers(seen, (seen.right - seen.left, seen.bottom - seen.top), &about, (200, 100), mix(&about, &Colours::default()))
        };
        let whole = Part { left: 0, top: 0, right: 100, bottom: 200 };
        let one = of(1, whole);
        assert!(near(&one.start[..2], &[0.0, 1.0]) && near(&one.across[..2], &[0.0, -1.0]) && near(&one.down[..2], &[1.0, 0.0]));
        // Only its upper half: that is the left half in the file.
        let upper = of(1, Part { bottom: 100, ..whole });
        assert!(near(&upper.start[..2], &[0.0, 1.0]) && near(&upper.down[..2], &[0.5, 0.0]));
        let three = of(3, whole);
        assert!(near(&three.start[..2], &[1.0, 0.0]) && near(&three.across[..2], &[0.0, 1.0]) && near(&three.down[..2], &[-1.0, 0.0]));
        let two = of(2, Part { left: 0, top: 0, right: 200, bottom: 100 });
        assert!(near(&two.start[..2], &[1.0, 1.0]) && near(&two.across[..2], &[-1.0, 0.0]) && near(&two.down[..2], &[0.0, -1.0]));
    }

    #[test]
    fn what_is_beside_the_picture_is_never_seen() {
        let whole = Part { left: 0, top: 0, right: 1920, bottom: 1080 };
        let of = |shown: (i32, i32)| numbers(whole, shown, &about(Coding::Usual, false), (1920, 1088), [[0.0; 4]; 3]);
        // The last line on the screen, in lines of the texture.
        let last = |all: &Numbers, plane: usize, high: f32| (all.start[plane + 1] + all.down[plane + 1] * (1.0 - 0.5 / high)) * 1088.0;
        let same = of((1920, 1080));
        // Not changed in size, every pixel is exactly one of the texture.
        assert!(near(&same.start[..2], &[0.0, 0.0]) && near(&same.down[..2], &[0.0, 1080.0 / 1088.0]));
        assert!(last(&same, 2, 1080.0) < 1079.01);
        let larger = of((3840, 2160));
        assert!(last(&larger, 0, 2160.0) < 1079.51 && last(&larger, 2, 2160.0) < 1079.01);
        assert!(larger.start[1] > 0.0 && larger.start[1] < 0.5 / 1088.0);
        assert_eq!(size_of::<Numbers>() % 16, 0);
    }
}
