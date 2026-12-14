//! Graphics resources shared by every surface: the compositor, text, icons and glass.
//!
//! Composition and every animation run in the system compositor, on the GPU. Text is the
//! one thing rasterised here, and it goes through the software rasteriser on purpose: a
//! hardware Direct3D device pulls the vendor's driver into the process and costs around
//! fifty megabytes, for glyphs that are drawn once and then only moved by the compositor.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use loftbar_core::color::Rgba;
use loftbar_core::geom::Size;
use loftbar_core::i18n::Lang;
use loftbar_core::icons::Icon;
use loftbar_core::scene::{HAlign, TextMeasure, TextStyle, Weight};
use loftbar_core::svg::{PathCmd, parse_path};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl};
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectSourceParameter, CompositionGraphicsDevice, CompositionPath, CompositionStretch,
    CompositionSurfaceBrush, Compositor,
};
use windows::Win32::Foundation::{E_BOUNDS, E_NOTIMPL, HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1ColorMatrix, CLSID_D2D1GaussianBlur, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_MULTI_THREADED,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
    ID2D1Device, ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1Geometry, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection,
    IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{AddFontResourceExW, FR_PRIVATE};
use windows::Win32::System::WinRT::Composition::{ICompositionDrawingSurfaceInterop, ICompositorInterop};
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    GRAPHICS_EFFECT_PROPERTY_MAPPING, IGeometrySource2DInterop, IGeometrySource2DInterop_Impl, IGraphicsEffectD2D1Interop,
    IGraphicsEffectD2D1Interop_Impl,
};
use windows::core::{ComObject, GUID, HSTRING, Interface, PCWSTR, Ref, implement, w};
use windows_numerics::{Matrix3x2, Vector2};

use crate::error::{Error, Result};

const FONT: PCWSTR = w!("Segoe UI Variable Text");
/// The backdrop is sampled under this name in the glass effect graph.
const BACKDROP: &str = "backdrop";
/// CSS `saturate(1.7)` from the design; brightness depends on the theme.
const GLASS_SATURATION: f32 = 1.7;
const MEASURE_CACHE_LIMIT: usize = 4096;
/// How many bytes of fetched pictures are kept ready. Past it, those shown longest ago
/// are let go: a folder of thousands of pictures is not all kept, but what was just
/// scrolled past is still there on the way back.
const FILE_ICON_BYTES: usize = 64 * 1024 * 1024;
/// The most icons remembered at all, counting those that turned out not to exist.
const FILE_ICON_COUNT: usize = 20_000;
/// Files of these kinds carry an icon of their own; all others share their kind's.
const OWN_ICON: [&str; 10] = ["exe", "lnk", "url", "ico", "cur", "ani", "scr", "appref-ms", "msc", "cpl"];

/// What a file's icon is known by: the file itself when it carries its own icon or a
/// picture of what is in it is wanted, otherwise its extension, which every file of
/// that kind shares.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconKey {
    name: String,
    /// Side of the icon, in pixels.
    px: u32,
    thumb: bool,
    /// The picture as it is, to its edges: its corners are left for whoever shows it.
    whole: bool,
}

impl IconKey {
    pub fn new(path: &Path, px: u32, thumb: bool) -> Self {
        let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let own = thumb || OWN_ICON.contains(&extension.as_str());
        let name = if own { path.to_string_lossy().to_lowercase() } else { format!(".{extension}") };
        Self { name, px, thumb, whole: false }
    }

    /// The key of the whole picture of what is in a file, fitted into `px` pixels.
    pub fn whole(path: &Path, px: u32) -> Self {
        Self { name: path.to_string_lossy().to_lowercase(), px, thumb: true, whole: true }
    }
}

/// An icon to fetch on a worker thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconRequest {
    pub key: IconKey,
    pub path: PathBuf,
    pub px: u32,
    /// A small picture of what is in the file, not the icon of its kind.
    pub thumb: bool,
    /// That picture as it is, to its edges, with no corners rounded.
    pub whole: bool,
}

/// Pixels of a fetched icon: rows top to bottom, four bytes a pixel, blue first,
/// colour already multiplied by alpha.
#[derive(Clone, PartialEq, Eq)]
pub struct IconBitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for IconBitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "IconBitmap({}x{})", self.width, self.height)
    }
}

enum FileIcon {
    /// Asked for; the answer has not come yet.
    Waiting,
    /// The file has no icon to show.
    Missing,
    Ready(CompositionSurfaceBrush),
}

// ── Effect description ──────────────────────────────────────────────────────────

/// A property of a Direct2D effect, held as plain data so the description is `Send`.
#[derive(Clone)]
enum Prop {
    F32(f32),
    U32(u32),
    Bool(bool),
    Floats(Vec<f32>),
}

enum Source {
    Parameter(CompositionEffectSourceParameter),
    Effect(ComObject<Effect>),
}

/// Describes one Direct2D effect to the compositor. The compositor identifies sources by
/// object identity while it walks the graph, so each source is created once and handed
/// out again on every request.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    id: GUID,
    props: Vec<Prop>,
    sources: Vec<Source>,
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn SetName(&self, _: &HSTRING) -> windows::core::Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> windows::core::Result<GUID> {
        Ok(self.id)
    }

    fn GetNamedPropertyMapping(&self, _: &PCWSTR, _: *mut u32, _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> windows::core::Result<()> {
        // No property of these effects is animated by name.
        Err(E_NOTIMPL.into())
    }

    fn GetPropertyCount(&self) -> windows::core::Result<u32> {
        Ok(self.props.len() as u32)
    }

    fn GetProperty(&self, index: u32) -> windows::core::Result<IPropertyValue> {
        let value = match self.props.get(index as usize).ok_or(E_BOUNDS)? {
            Prop::F32(v) => PropertyValue::CreateSingle(*v)?,
            Prop::U32(v) => PropertyValue::CreateUInt32(*v)?,
            Prop::Bool(v) => PropertyValue::CreateBoolean(*v)?,
            Prop::Floats(v) => PropertyValue::CreateSingleArray(v)?,
        };
        value.cast()
    }

    fn GetSource(&self, index: u32) -> windows::core::Result<IGraphicsEffectSource> {
        match self.sources.get(index as usize).ok_or(E_BOUNDS)? {
            Source::Parameter(parameter) => parameter.cast(),
            Source::Effect(effect) => Ok(effect.to_interface()),
        }
    }

    fn GetSourceCount(&self) -> windows::core::Result<u32> {
        Ok(self.sources.len() as u32)
    }
}

/// Saturation and brightness as one 5×4 colour matrix (rows are the input channels).
fn glass_matrix(saturation: f32, brightness: f32) -> Vec<f32> {
    const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
    let mut matrix = vec![0.0; 20];
    for (input, luma) in LUMA.iter().enumerate() {
        for output in 0..3 {
            let keep = if input == output { saturation } else { 0.0 };
            matrix[input * 4 + output] = (luma * (1.0 - saturation) + keep) * brightness;
        }
    }
    matrix[3 * 4 + 3] = 1.0;
    matrix
}

// ── Geometry hand-over ──────────────────────────────────────────────────────────

/// A Direct2D geometry that may be shared between threads.
struct SharedGeometry(ID2D1Geometry);

// SAFETY: the geometry comes from a factory created with
// D2D1_FACTORY_TYPE_MULTI_THREADED, whose resources Direct2D serialises internally, and
// it is immutable once its sink is closed.
unsafe impl Send for SharedGeometry {}
// SAFETY: as above.
unsafe impl Sync for SharedGeometry {}

/// Hands a Direct2D geometry to the compositor.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct GeometrySource(SharedGeometry);

impl IGeometrySource2D_Impl for GeometrySource_Impl {}

impl IGeometrySource2DInterop_Impl for GeometrySource_Impl {
    fn GetGeometry(&self) -> windows::core::Result<ID2D1Geometry> {
        Ok(self.0.0.clone())
    }

    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> windows::core::Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

// ── Gfx ─────────────────────────────────────────────────────────────────────────

type MeasureKey = (String, u32, Weight, Option<u32>);

/// A piece of text and how to draw it. `size` is the font size in pixels.
#[derive(Clone, Copy)]
pub(crate) struct TextRun<'a> {
    pub text: &'a str,
    pub size: f32,
    pub weight: Weight,
    pub color: Rgba,
    pub align: HAlign,
    pub wrap: bool,
}

pub struct Gfx {
    compositor: Compositor,
    graphics: CompositionGraphicsDevice,
    d2d: ID2D1Factory1,
    dwrite: IDWriteFactory,
    /// Keeps the rasteriser alive for as long as surfaces are drawn with it.
    _device: ID2D1Device,
    /// The language text is shaped for: it decides between glyph variants.
    lang: RefCell<Lang>,
    formats: RefCell<HashMap<(u32, Weight), IDWriteTextFormat>>,
    /// The family text is written in, when it is not the one Windows writes its own in.
    font: RefCell<Option<String>>,
    /// What every size of text is multiplied by.
    text_scale: Cell<f32>,
    /// The families kept beside the settings, which Windows knows nothing of.
    own_fonts: RefCell<Option<(IDWriteFontCollection, Vec<String>)>>,
    icons: RefCell<HashMap<Icon, CompositionPath>>,
    glass: RefCell<HashMap<(u32, bool), CompositionBrush>>,
    measures: RefCell<HashMap<MeasureKey, Size>>,
    file_icons: RefCell<FileIcons>,
    wanted_icons: RefCell<Vec<IconRequest>>,
}

/// A fetched picture with what is needed to decide when to let it go.
struct Kept {
    icon: FileIcon,
    /// Pixels it holds, in bytes.
    bytes: usize,
    /// When it was last asked for, on a clock that ticks once for every asking.
    used: u64,
}

#[derive(Default)]
struct FileIcons {
    kept: HashMap<IconKey, Kept>,
    bytes: usize,
    clock: u64,
}

impl FileIcons {
    fn get(&mut self, key: &IconKey) -> Option<&FileIcon> {
        self.clock += 1;
        let clock = self.clock;
        self.kept.get_mut(key).map(|kept| {
            kept.used = clock;
            &kept.icon
        })
    }

    fn peek(&self, key: &IconKey) -> Option<&FileIcon> {
        self.kept.get(key).map(|kept| &kept.icon)
    }

    fn put(&mut self, key: IconKey, icon: FileIcon, bytes: usize) {
        self.clock += 1;
        if let Some(old) = self.kept.insert(key, Kept { icon, bytes, used: self.clock }) {
            self.bytes -= old.bytes;
        }
        self.bytes += bytes;
        if self.bytes > FILE_ICON_BYTES || self.kept.len() > FILE_ICON_COUNT {
            self.let_go();
        }
    }

    /// Drops what was asked for longest ago, down to three quarters of what may be
    /// kept, so that this is not done again at the very next picture. Visuals on screen
    /// hold their own brushes and are not disturbed.
    fn let_go(&mut self) {
        let mut by_age: Vec<(u64, IconKey)> = self.kept.iter().map(|(key, kept)| (kept.used, key.clone())).collect();
        by_age.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in by_age {
            if self.bytes <= FILE_ICON_BYTES / 4 * 3 && self.kept.len() <= FILE_ICON_COUNT / 4 * 3 {
                break;
            }
            if let Some(gone) = self.kept.remove(&key) {
                self.bytes -= gone.bytes;
            }
        }
    }
}

fn weight(weight: Weight) -> DWRITE_FONT_WEIGHT {
    DWRITE_FONT_WEIGHT(match weight {
        Weight::Regular => 400,
        Weight::Medium => 500,
        Weight::Semibold => 600,
    })
}

impl Gfx {
    pub fn new() -> Result<Self> {
        let compositor = Compositor::new()?;
        // SAFETY: plain factory and device creation; every out-parameter is a local that
        // outlives its call, and the interfaces are released by their wrappers.
        unsafe {
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut d3d = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let dxgi: IDXGIDevice = d3d.ok_or_else(|| Error::new("no software rasteriser is available"))?.cast()?;
            let device = d2d.CreateDevice(&dxgi)?;
            let graphics = compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device)?;
            Ok(Self {
                compositor,
                graphics,
                d2d,
                dwrite,
                _device: device,
                lang: RefCell::default(),
                formats: RefCell::default(),
                font: RefCell::default(),
                text_scale: Cell::new(1.0),
                own_fonts: RefCell::default(),
                icons: RefCell::default(),
                glass: RefCell::default(),
                measures: RefCell::default(),
                file_icons: RefCell::default(),
                wanted_icons: RefCell::default(),
            })
        }
    }

    pub(crate) fn compositor(&self) -> &Compositor {
        &self.compositor
    }

    /// Text from now on is shaped for `lang`. Everything measured before is forgotten.
    pub fn set_language(&self, lang: Lang) {
        if self.lang.replace(lang) != lang {
            self.formats.borrow_mut().clear();
            self.measures.borrow_mut().clear();
        }
    }

    /// Text from now on is written in `family`, or in the font of Windows when there is
    /// none, at `scale` times the size asked for. Everything measured before is forgotten. Says whether anything changed:
    /// what is on screen then has to be drawn again.
    pub fn set_font(&self, family: Option<&str>, scale: f32) -> bool {
        let scale = scale.clamp(0.5, 2.0);
        if self.font.borrow().as_deref() == family && self.text_scale.get() == scale {
            return false;
        }
        *self.font.borrow_mut() = family.map(str::to_owned);
        self.text_scale.set(scale);
        self.formats.borrow_mut().clear();
        self.measures.borrow_mut().clear();
        true
    }

    /// The names of the families in a collection, in the order it holds them.
    fn families_in(collection: &IDWriteFontCollection) -> Vec<String> {
        // SAFETY: the collection is alive; every buffer is as long as the string it is
        // given for, plus the NUL, and outlives the call that fills it.
        unsafe {
            (0..collection.GetFontFamilyCount())
                .filter_map(|index| {
                    let names = collection.GetFontFamily(index).ok()?.GetFamilyNames().ok()?;
                    // The English name where there is one: it is the one a family is asked for by.
                    let (mut at, mut found) = (0u32, false.into());
                    let _ = names.FindLocaleName(w!("en-us"), &mut at, &mut found);
                    let at = if found.as_bool() { at } else { 0 };
                    let mut name = vec![0u16; names.GetStringLength(at).ok()? as usize + 1];
                    names.GetString(at, &mut name).ok()?;
                    name.pop();
                    Some(String::from_utf16_lossy(&name))
                })
                .collect()
        }
    }

    /// The families installed in Windows, by name.
    pub fn system_fonts(&self) -> Vec<String> {
        let mut collection = None;
        // SAFETY: the out-parameter outlives the call.
        let listed = unsafe { self.dwrite.GetSystemFontCollection(&mut collection, false) };
        collection.filter(|_| listed.is_ok()).map(|collection| Self::families_in(&collection)).unwrap_or_default()
    }

    /// Takes the font files kept beside the settings as families text can be written
    /// in, in place of whatever was taken before, and returns the names of those
    /// families. Files that are not fonts are passed over by DirectWrite.
    pub fn load_fonts(&self, files: &[PathBuf]) -> Vec<String> {
        let collection = self.collection_of(files);
        let names = collection.as_ref().map(Self::families_in).unwrap_or_default();
        *self.own_fonts.borrow_mut() = collection.map(|collection| (collection, names.clone()));
        self.formats.borrow_mut().clear();
        self.measures.borrow_mut().clear();
        names
    }

    /// The names of the families the given font files hold.
    pub fn families_of(&self, files: &[PathBuf]) -> Vec<String> {
        self.collection_of(files).as_ref().map(Self::families_in).unwrap_or_default()
    }

    fn collection_of(&self, files: &[PathBuf]) -> Option<IDWriteFontCollection> {
        if files.is_empty() {
            return None;
        }
        // SAFETY: every path is NUL-terminated and outlives the call it is passed to; the
        // interfaces are used on the thread that made them.
        unsafe {
            let factory: IDWriteFactory5 = self.dwrite.cast().ok()?;
            let builder = factory.CreateFontSetBuilder().ok()?;
            for file in files {
                let Ok(path) = crate::shell::wide(file) else { continue };
                // A file DirectWrite will not take as a font is left out, not fatal.
                if let Ok(reference) = self.dwrite.CreateFontFileReference(PCWSTR(path.as_ptr()), None) {
                    let _ = builder.AddFontFile(&reference);
                    // The text field is a control of Windows and draws with GDI, which
                    // has to be told of the file separately, for this process alone.
                    AddFontResourceExW(PCWSTR(path.as_ptr()), FR_PRIVATE, None);
                }
            }
            let set = builder.CreateFontSet().ok()?;
            factory.CreateFontCollectionFromFontSet(&set).ok()?.cast().ok()
        }
    }

    fn format(&self, size: f32, style_weight: Weight) -> Result<IDWriteTextFormat> {
        let key = (size.to_bits(), style_weight);
        if let Some(format) = self.formats.borrow().get(&key) {
            return Ok(format.clone());
        }
        let locale = HSTRING::from(self.lang.borrow().locale());
        let chosen = self.font.borrow().clone();
        let family = chosen.as_deref().map(HSTRING::from);
        // A family kept beside the settings is found in the collection made of those
        // files; any other is looked for among the fonts of Windows, which also has an
        // answer when there is no such family.
        let own = self.own_fonts.borrow();
        let own =
            own.as_ref().filter(|(_, names)| chosen.as_ref().is_some_and(|name| names.contains(name))).map(|(collection, _)| collection);
        // SAFETY: the family name and the locale are NUL-terminated and outlive the call.
        let format = unsafe {
            self.dwrite.CreateTextFormat(
                family.as_ref().map_or(FONT, |name| PCWSTR(name.as_ptr())),
                own,
                weight(style_weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size * self.text_scale.get(),
                &locale,
            )?
        };
        self.formats.borrow_mut().insert(key, format.clone());
        Ok(format)
    }

    fn layout(&self, text: &str, size: f32, style_weight: Weight, max: Size) -> Result<IDWriteTextLayout> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let format = self.format(size, style_weight)?;
        // SAFETY: the text slice and the format outlive the call.
        Ok(unsafe { self.dwrite.CreateTextLayout(&utf16, &format, max.w, max.h)? })
    }

    fn measure_uncached(&self, text: &str, style: TextStyle, max_width: Option<f32>) -> Result<Size> {
        let layout = self.layout(text, style.size, style.weight, Size::new(max_width.unwrap_or(100_000.0), 100_000.0))?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: `metrics` outlives the calls.
        unsafe {
            layout.SetWordWrapping(if max_width.is_some() { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            layout.GetMetrics(&mut metrics)?;
        }
        Ok(Size::new(metrics.widthIncludingTrailingWhitespace, metrics.height))
    }

    /// Draws a run of text into a new surface of `width`×`height` pixels and returns a
    /// brush that shows it.
    pub(crate) fn text_brush(&self, run: &TextRun, width: f32, height: f32) -> Result<CompositionSurfaceBrush> {
        let TextRun { text, size, weight: style_weight, color, align, wrap } = *run;
        let pixels = windows::Foundation::Size { Width: width.ceil().max(1.0), Height: height.ceil().max(1.0) };
        let surface =
            self.graphics.CreateDrawingSurface(pixels, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        let layout = self.layout(text, size, style_weight, Size::new(pixels.Width, pixels.Height))?;
        let ink = D2D1_COLOR_F { r: f32::from(color.r) / 255.0, g: f32::from(color.g) / 255.0, b: f32::from(color.b) / 255.0, a: color.a };
        // SAFETY: BeginDraw hands out a device context that is used and dropped before
        // the matching EndDraw; every pointer passed refers to a local that outlives
        // its call.
        unsafe {
            layout.SetTextAlignment(match align {
                HAlign::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                HAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                HAlign::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if wrap {
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            } else {
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&layout)?;
                let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                layout.SetTrimming(&trimming, &ellipsis)?;
            }

            let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
            let mut origin = POINT::default();
            let context: ID2D1DeviceContext = interop.BeginDraw(None, &mut origin)?;
            // The surface is a region of a larger atlas: draw at the offset it reports.
            context.SetTransform(&Matrix3x2::translation(origin.x as f32, origin.y as f32));
            context.Clear(Some(&D2D1_COLOR_F::default()));
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = context.CreateSolidColorBrush(&ink, None)?;
            context.DrawTextLayout(Vector2::zero(), &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            drop((brush, context));
            interop.EndDraw()?;
        }
        Ok(self.compositor.CreateSurfaceBrushWithSurface(&surface)?)
    }

    // ── File icons ──────────────────────────────────────────────────────────────

    /// The icon of the file at `path`, `px` pixels square, if it has been fetched. An
    /// icon asked for the first time is put on the list of those to fetch.
    pub(crate) fn file_icon(&self, path: &Path, px: u32, thumb: bool) -> Option<CompositionSurfaceBrush> {
        self.fetched(IconKey::new(path, px, thumb), path)
    }

    /// The whole picture of what is in the file at `path`, fitted into `px` pixels, if
    /// it has been fetched; asked for the first time, it is put on the list too.
    pub(crate) fn file_picture(&self, path: &Path, px: u32) -> Option<CompositionSurfaceBrush> {
        self.fetched(IconKey::whole(path, px), path)
    }

    fn fetched(&self, key: IconKey, path: &Path) -> Option<CompositionSurfaceBrush> {
        let mut icons = self.file_icons.borrow_mut();
        match icons.get(&key) {
            Some(FileIcon::Ready(brush)) => return Some(brush.clone()),
            Some(FileIcon::Waiting | FileIcon::Missing) => return None,
            None => {}
        }
        icons.put(key.clone(), FileIcon::Waiting, 0);
        let (px, thumb, whole) = (key.px, key.thumb, key.whole);
        self.wanted_icons.borrow_mut().push(IconRequest { key, path: path.to_owned(), px, thumb, whole });
        None
    }

    /// Whether the whole picture of this file has been fetched, and whether the shell
    /// was asked for it and had none.
    pub(crate) fn has_file_picture(&self, path: &Path, px: u32) -> bool {
        matches!(self.file_icons.borrow().peek(&IconKey::whole(path, px)), Some(FileIcon::Ready(_)))
    }

    pub(crate) fn lacks_file_picture(&self, path: &Path, px: u32) -> bool {
        matches!(self.file_icons.borrow().peek(&IconKey::whole(path, px)), Some(FileIcon::Missing))
    }

    pub(crate) fn has_file_icon(&self, path: &Path, px: u32, thumb: bool) -> bool {
        matches!(self.file_icons.borrow().peek(&IconKey::new(path, px, thumb)), Some(FileIcon::Ready(_)))
    }

    /// The shell was asked for a picture of this file and had none.
    pub(crate) fn lacks_file_icon(&self, path: &Path, px: u32) -> bool {
        matches!(self.file_icons.borrow().peek(&IconKey::new(path, px, true)), Some(FileIcon::Missing))
    }

    /// The icons asked for since the last call, to be fetched away from this thread.
    pub fn take_icon_requests(&self) -> Vec<IconRequest> {
        std::mem::take(&mut self.wanted_icons.borrow_mut())
    }

    /// Takes in a fetched icon, or the news that there is none.
    pub fn store_file_icon(&self, key: IconKey, bitmap: Option<IconBitmap>) {
        let bytes = bitmap.as_ref().map_or(0, |bitmap| bitmap.bgra.len());
        let icon = bitmap.and_then(|bitmap| self.bitmap_brush(&bitmap).ok()).map_or(FileIcon::Missing, FileIcon::Ready);
        self.file_icons.borrow_mut().put(key, icon, bytes);
    }

    /// An icon that was asked for will not be fetched after all: it is asked for again
    /// the next time something wants it.
    pub fn forget_file_icon(&self, key: &IconKey) {
        let mut icons = self.file_icons.borrow_mut();
        if matches!(icons.peek(key), Some(FileIcon::Waiting)) {
            icons.kept.remove(key);
        }
    }

    fn bitmap_brush(&self, bitmap: &IconBitmap) -> Result<CompositionSurfaceBrush> {
        let (width, height) = (bitmap.width, bitmap.height);
        let pitch = width.checked_mul(4).filter(|_| width > 0 && height > 0 && width <= 1024 && height <= 1024);
        let pitch = pitch.filter(|pitch| bitmap.bgra.len() == (*pitch as usize) * height as usize);
        let pitch = pitch.ok_or_else(|| Error::new("an icon bitmap of an impossible size"))?;
        let pixels = windows::Foundation::Size { Width: width as f32, Height: height as f32 };
        let surface =
            self.graphics.CreateDrawingSurface(pixels, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        // SAFETY: the pixel buffer is `pitch` × `height` bytes, checked above, and outlives
        // the call that copies it; the device context is used and dropped between
        // BeginDraw and EndDraw.
        unsafe {
            let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
            let mut origin = POINT::default();
            let context: ID2D1DeviceContext = interop.BeginDraw(None, &mut origin)?;
            let target: ID2D1RenderTarget = context.cast()?;
            target.SetTransform(&Matrix3x2::translation(origin.x as f32, origin.y as f32));
            target.Clear(Some(&D2D1_COLOR_F::default()));
            let copied = target.CreateBitmap(D2D_SIZE_U { width, height }, Some(bitmap.bgra.as_ptr().cast()), pitch, &properties);
            if let Ok(image) = &copied {
                target.DrawBitmap(image, None, 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            drop((target, context));
            interop.EndDraw()?;
            copied?;
        }
        let brush = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        // A picture that is not square keeps its proportions inside the square it is shown in.
        brush.SetStretch(CompositionStretch::Uniform)?;
        Ok(brush)
    }

    /// The icon's outline in its 24-unit view box, ready for a compositor shape.
    pub(crate) fn icon_path(&self, icon: Icon) -> Result<CompositionPath> {
        if let Some(path) = self.icons.borrow().get(&icon) {
            return Ok(path.clone());
        }
        let commands = parse_path(icon.path()).map_err(|e| Error::new(format!("icon {icon:?}: {e:?}")))?;
        let point = |p: loftbar_core::geom::Point| Vector2::new(p.x, p.y);
        // SAFETY: the sink is used between Open and Close on this thread only, and every
        // figure that is begun is ended before the sink closes.
        let geometry = unsafe {
            let geometry = self.d2d.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            let mut open = false;
            let mut pen = Vector2::zero();
            for command in commands {
                if !matches!(command, PathCmd::Move(_)) && !open {
                    sink.BeginFigure(pen, D2D1_FIGURE_BEGIN_HOLLOW);
                    open = true;
                }
                match command {
                    PathCmd::Move(to) => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                        sink.BeginFigure(point(to), D2D1_FIGURE_BEGIN_HOLLOW);
                        open = true;
                        pen = point(to);
                    }
                    PathCmd::Line(to) => {
                        sink.AddLine(point(to));
                        pen = point(to);
                    }
                    PathCmd::Cubic(c1, c2, to) => {
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: point(c1), point2: point(c2), point3: point(to) });
                        pen = point(to);
                    }
                    PathCmd::Arc { radii, rotation, large, sweep, to } => {
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: point(to),
                            size: D2D_SIZE_F { width: radii.w, height: radii.h },
                            rotationAngle: rotation,
                            sweepDirection: if sweep { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                            arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                        });
                        pen = point(to);
                    }
                    PathCmd::Close => {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            sink.Close()?;
            geometry.cast::<ID2D1Geometry>()?
        };
        let source: IGeometrySource2D = GeometrySource(SharedGeometry(geometry)).into();
        let path = CompositionPath::Create(&source)?;
        self.icons.borrow_mut().insert(icon, path.clone());
        Ok(path)
    }

    /// A brush that shows what is behind the window, blurred by `blur` pixels and with
    /// its colours lifted the way the design's glass does.
    pub(crate) fn glass_brush(&self, blur: f32, light: bool) -> Result<CompositionBrush> {
        let key = (blur.round() as u32, light);
        if let Some(brush) = self.glass.borrow().get(&key) {
            return Ok(brush.clone());
        }
        let parameter = CompositionEffectSourceParameter::Create(&HSTRING::from(BACKDROP))?;
        // Gaussian blur: standard deviation, optimisation (balanced), border mode (hard).
        let blurred = ComObject::new(Effect {
            id: CLSID_D2D1GaussianBlur,
            props: vec![Prop::F32(blur.clamp(0.0, 250.0)), Prop::U32(1), Prop::U32(1)],
            sources: vec![Source::Parameter(parameter)],
        });
        // Colour matrix: the matrix, alpha mode (premultiplied), clamp output.
        let brightness = if light { 1.1 } else { 0.8 };
        let graded: IGraphicsEffect = Effect {
            id: CLSID_D2D1ColorMatrix,
            props: vec![Prop::Floats(glass_matrix(GLASS_SATURATION, brightness)), Prop::U32(1), Prop::Bool(true)],
            sources: vec![Source::Effect(blurred)],
        }
        .into();
        let brush = self.compositor.CreateEffectFactory(&graded)?.CreateBrush()?;
        brush.SetSourceParameter(&HSTRING::from(BACKDROP), &self.compositor.CreateHostBackdropBrush()?)?;
        let brush: CompositionBrush = brush.cast()?;
        self.glass.borrow_mut().insert(key, brush.clone());
        Ok(brush)
    }
}

impl TextMeasure for Gfx {
    fn measure(&self, text: &str, style: TextStyle, max_width: Option<f32>) -> Size {
        let key = (text.to_owned(), style.size.to_bits(), style.weight, max_width.map(f32::to_bits));
        if let Some(size) = self.measures.borrow().get(&key) {
            return *size;
        }
        // If DirectWrite cannot lay the text out, an estimate keeps the layout sane.
        let estimate = Size::new(text.chars().count() as f32 * style.size * 0.55, style.line());
        let size = self.measure_uncached(text, style, max_width).unwrap_or(estimate);
        let mut cache = self.measures.borrow_mut();
        if cache.len() >= MEASURE_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, size);
        size
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use loftbar_core::scene::{TextMeasure, TextStyle, Weight};

    use super::{FILE_ICON_BYTES, FileIcon, FileIcons, Gfx, IconKey, glass_matrix};

    #[test]
    fn pictures_shown_longest_ago_are_let_go_first_and_those_just_used_are_kept() {
        let key = |n: usize| IconKey::new(Path::new(&format!("C:\\pictures\\{n}.png")), 40, true);
        let mut icons = FileIcons::default();
        let each = FILE_ICON_BYTES / 10;
        for n in 0..10 {
            icons.put(key(n), FileIcon::Missing, each);
        }
        assert_eq!(icons.kept.len(), 10, "exactly what may be kept");
        // The first is looked at again: it is no longer the one unused for longest.
        assert!(icons.get(&key(0)).is_some());
        icons.put(key(10), FileIcon::Missing, each);
        assert!(icons.peek(&key(0)).is_some() && icons.peek(&key(10)).is_some(), "what was just used stays");
        assert!(icons.peek(&key(1)).is_none() && icons.peek(&key(2)).is_none(), "the oldest went");
        assert!(icons.bytes <= FILE_ICON_BYTES / 4 * 3 && icons.bytes == icons.kept.len() * each);
    }

    #[test]
    fn programs_and_shortcuts_have_icons_of_their_own_and_other_files_share_one() {
        let key = |path: &str| IconKey::new(Path::new(path), 32, false);
        assert_ne!(key("C:\\Games\\Steam.lnk"), key("C:\\Games\\Doom.lnk"));
        assert_ne!(key("C:\\a\\setup.exe"), key("C:\\b\\setup.exe"));
        assert_eq!(key("C:\\a\\notes.TXT"), key("D:\\b\\other.txt"));
        assert_eq!(key("C:\\Games\\STEAM.LNK"), key("c:\\games\\steam.lnk"), "Windows paths ignore case");
        assert_eq!(key("C:\\a\\README"), key("C:\\b\\LICENSE"), "files without an extension are one kind");
        assert_ne!(
            IconKey::new(Path::new("a.txt"), 32, false),
            IconKey::new(Path::new("a.txt"), 48, false),
            "each size is fetched for itself"
        );
        let thumb = |path: &str| IconKey::new(Path::new(path), 40, true);
        assert_ne!(thumb("C:\\a\\кот.png"), thumb("C:\\a\\пёс.png"), "every picture has a picture of its own");
        assert_ne!(thumb("C:\\a\\кот.png"), IconKey::new(Path::new("C:\\a\\кот.png"), 40, false));
    }

    #[test]
    fn the_identity_matrix_leaves_colours_alone() {
        let m = glass_matrix(1.0, 1.0);
        let expected = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        for (got, want) in m.iter().zip(expected) {
            assert!((got - want).abs() < 1e-6, "{m:?}");
        }
    }

    #[test]
    fn zero_saturation_gives_every_channel_the_same_luminance() {
        let m = glass_matrix(0.0, 1.0);
        for input in 0..3 {
            assert_eq!(m[input * 4], m[input * 4 + 1]);
            assert_eq!(m[input * 4], m[input * 4 + 2]);
        }
        let white: f32 = (0..3).map(|input| m[input * 4]).sum();
        assert!((white - 1.0).abs() < 1e-6, "grey stays as bright as it was");
    }

    #[test]
    fn brightness_scales_colour_but_not_alpha() {
        let (plain, dimmed) = (glass_matrix(1.7, 1.0), glass_matrix(1.7, 0.8));
        assert!((dimmed[0] - plain[0] * 0.8).abs() < 1e-6);
        assert_eq!(dimmed[15], 1.0);
    }

    #[test]
    fn windows_has_fonts_and_text_is_measured_in_the_one_chosen() {
        let Ok(gfx) = Gfx::new() else { return };
        let fonts = gfx.system_fonts();
        assert!(fonts.iter().any(|name| name == "Segoe UI") && fonts.iter().any(|name| name == "Consolas"), "{} families", fonts.len());
        let style = TextStyle::new(14.0, Weight::Regular);
        let usual = gfx.measure("WWWWiiii", style, None);
        assert!(gfx.set_font(Some("Consolas"), 1.0) && !gfx.set_font(Some("Consolas"), 1.0), "said once, when it changes");
        let fixed = gfx.measure("WWWWiiii", style, None);
        assert_ne!(usual.w, fixed.w, "another family, another width");
        assert_eq!(
            gfx.measure("WWWW", style, None).w,
            gfx.measure("iiii", style, None).w,
            "every letter of Consolas is as wide as the next"
        );
        assert!(gfx.set_font(None, 1.0));
        assert_eq!(gfx.measure("WWWWiiii", style, None), usual);
        // Larger text is wider and taller by as much as was asked.
        assert!(gfx.set_font(None, 1.25));
        let larger = gfx.measure("WWWWiiii", style, None);
        assert!((larger.w / usual.w - 1.25).abs() < 0.05 && larger.h > usual.h, "{usual:?} {larger:?}");
        assert!(gfx.set_font(None, 1.0));
        // Files that are not fonts make no family, and nothing breaks.
        assert!(gfx.families_of(&[PathBuf::from("C:\\Windows\\win.ini")]).is_empty());
        assert!(gfx.load_fonts(&[]).is_empty());
    }
}
