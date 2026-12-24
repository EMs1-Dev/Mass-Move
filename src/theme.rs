//! Material colour roles (2025 "Expressive" colour rules) and text styles.

use eframe::egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use material_colors::{
    color::Rgb,
    dynamic_color::{SpecVersion, Variant},
    scheme::Scheme,
    theme::ThemeBuilder,
};
use std::{cell::Cell, sync::Arc};

macro_rules! colors {
    ($($name:ident),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq)]
        pub struct Colors { $(pub $name: Color32),* }

        impl Colors {
            fn from_scheme(s: &Scheme) -> Self {
                Self { $($name: Color32::from_rgb(s.$name.red, s.$name.green, s.$name.blue)),* }
            }
            pub fn mix(a: &Self, b: &Self, t: f32) -> Self {
                Self { $($name: mix(a.$name, b.$name, t)),* }
            }
        }
    };
}

colors!(
    primary,
    on_primary,
    primary_container,
    on_primary_container,
    inverse_primary,
    secondary,
    secondary_container,
    on_secondary_container,
    tertiary,
    on_tertiary,
    tertiary_container,
    on_tertiary_container,
    error,
    on_error,
    error_container,
    on_error_container,
    surface,
    surface_container_lowest,
    surface_container_low,
    surface_container,
    surface_container_high,
    surface_container_highest,
    on_surface,
    on_surface_variant,
    outline,
    outline_variant,
    inverse_surface,
    inverse_on_surface,
);

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// Colour at the given opacity (0..1).
pub fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// The teal of the app icon.
const SEED: u32 = 0x00a39a;

pub fn palette(dark: bool) -> Colors {
    let theme = ThemeBuilder::with_source(Rgb::from_u32(SEED))
        .variant(Variant::TonalSpot)
        .spec_version(SpecVersion::Spec2025)
        .build();
    Colors::from_scheme(if dark { &theme.schemes.dark } else { &theme.schemes.light })
}

thread_local! {
    static CURRENT: Cell<Colors> = Cell::new(palette(false));
}

/// The colours in use right now.
pub fn th() -> Colors {
    CURRENT.with(Cell::get)
}

pub fn set(c: Colors) {
    CURRENT.with(|x| x.set(c));
}

// ---- type ----

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn label(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("label".into()))
}
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}
pub fn icon_font(size: f32, filled: bool) -> FontId {
    FontId::new(size, FontFamily::Name(if filled { "icons_fill" } else { "icons" }.into()))
}

pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let files: [(&str, &'static [u8]); 5] = [
        ("body", include_bytes!("../assets/body.ttf")),
        ("label", include_bytes!("../assets/label.ttf")),
        ("display", include_bytes!("../assets/display.ttf")),
        ("icons", include_bytes!("../assets/icons.ttf")),
        ("icons_fill", include_bytes!("../assets/icons_fill.ttf")),
    ];
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes) in files {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut chain = vec![name.to_owned()];
        chain.extend(fallback.iter().cloned());
        let family = if name == "body" { FontFamily::Proportional } else { FontFamily::Name(name.into()) };
        f.families.insert(family, chain);
    }
    f
}
