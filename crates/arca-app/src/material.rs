//! Window material selection for the M0 platform feasibility check.
//!
//! Each variant maps to an upstream GPUI [`WindowBackgroundAppearance`]; Arca
//! does not ship a platform patch for this spike. The solid variant is the
//! always-available fallback; on Windows, upstream GPUI decides whether the
//! requested backdrop is supported by the running build.

use gpui_kit::WindowBackgroundAppearance;

/// Window background material shown by the feasibility window.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Material {
    /// Opaque theme background; the required fallback on every system.
    #[default]
    Solid,
    /// DWM Acrylic blur (`ACCENT_ENABLE_ACRYLICBLURBEHIND`).
    Acrylic,
    /// DWM system backdrop (`DWMSBT_MAINWINDOW`), Windows 11 22H2+.
    Mica,
}

impl Material {
    /// Selector order in the UI.
    pub(crate) const ALL: [Material; 3] = [Material::Solid, Material::Acrylic, Material::Mica];

    /// Stable element-ID suffix for selector buttons.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Material::Solid => "solid",
            Material::Acrylic => "acrylic",
            Material::Mica => "mica",
        }
    }

    /// User-facing label.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Material::Solid => "Solid",
            Material::Acrylic => "Acrylic",
            Material::Mica => "Mica",
        }
    }

    /// Requested upstream window background appearance.
    pub(crate) fn appearance(self) -> WindowBackgroundAppearance {
        match self {
            Material::Solid => WindowBackgroundAppearance::Opaque,
            Material::Acrylic => WindowBackgroundAppearance::Blurred,
            Material::Mica => WindowBackgroundAppearance::MicaBackdrop,
        }
    }

    /// Alpha applied to the root theme surface. Solid paints a fully opaque
    /// background; translucent materials leave room for the DWM backdrop.
    pub(crate) fn root_opacity(self) -> f32 {
        match self {
            Material::Solid => 1.0,
            Material::Acrylic => 0.55,
            Material::Mica => 0.65,
        }
    }

    /// Alpha applied to the sidebar surface over the root surface.
    pub(crate) fn sidebar_opacity(self) -> f32 {
        match self {
            Material::Solid => 1.0,
            Material::Acrylic => 0.6,
            Material::Mica => 0.7,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_is_the_default_and_only_opaque_material() {
        assert_eq!(Material::default(), Material::Solid);
        for material in Material::ALL {
            let opaque = material.root_opacity() >= 1.0;
            assert_eq!(opaque, material == Material::Solid, "{material:?}");
            assert!(
                material.root_opacity() > 0.0 && material.root_opacity() <= 1.0,
                "{material:?}"
            );
            assert!(
                material.sidebar_opacity() > 0.0 && material.sidebar_opacity() <= 1.0,
                "{material:?}"
            );
        }
    }

    #[test]
    fn materials_map_to_distinct_upstream_appearances() {
        assert_eq!(
            Material::Solid.appearance(),
            WindowBackgroundAppearance::Opaque
        );
        assert_eq!(
            Material::Acrylic.appearance(),
            WindowBackgroundAppearance::Blurred
        );
        assert_eq!(
            Material::Mica.appearance(),
            WindowBackgroundAppearance::MicaBackdrop
        );
        let mut keys: Vec<&str> = Material::ALL.iter().map(|m| m.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Material::ALL.len());
        let mut labels: Vec<&str> = Material::ALL.iter().map(|m| m.label()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), Material::ALL.len());
    }
}
