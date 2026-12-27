//! Plaque font selection for the city-name plaque.
//!
//! Every font is embedded as a Latin-1 subset (see `THIRD_PARTY_NOTICES.md`
//! for origins and licenses). The stencil fonts keep their letter counters
//! connected by design, so cut-out letters need no post-hoc stencil bridges
//! at any size; the classic DejaVu Serif encloses its counters and relies on
//! the second connect pass in [`crate::cutout_geometry::build_cutout`].

/// One embeddable font for the city-name plaque outline text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PlaqueFont {
    /// Stencil serif in bold weight; counters are connected by design.
    #[default]
    StardosStencilBold,
    /// Stencil serif in regular weight; counters are connected by design.
    StardosStencilRegular,
    /// Stencil sans; counters are connected by design.
    AllertaStencil,
    /// Classic book serif; enclosed counters need stencil bridges when cut.
    DejaVuSerif,
}

impl PlaqueFont {
    /// All selectable fonts, in UI order.
    pub const ALL: [Self; 4] = [
        Self::StardosStencilBold,
        Self::StardosStencilRegular,
        Self::AllertaStencil,
        Self::DejaVuSerif,
    ];

    /// Stable slug used by the shared-URL `font` parameter.
    pub fn id_slug(self) -> &'static str {
        match self {
            Self::StardosStencilBold => "stardos-bold",
            Self::StardosStencilRegular => "stardos",
            Self::AllertaStencil => "allerta",
            Self::DejaVuSerif => "dejavu-serif",
        }
    }

    /// Resolves a shared-URL `font` slug back to a font.
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|font| font.id_slug() == slug)
    }

    /// Whether this font keeps letter counters connected by design, so the
    /// cut-out letters form no separate counter islands.
    pub fn has_stencil_gaps(self) -> bool {
        !matches!(self, Self::DejaVuSerif)
    }

    /// The embedded Latin-1 subset of this font.
    pub(crate) fn font_data(self) -> &'static [u8] {
        match self {
            Self::StardosStencilBold => include_bytes!("stardos_stencil_bold_subset.ttf"),
            Self::StardosStencilRegular => include_bytes!("stardos_stencil_regular_subset.ttf"),
            Self::AllertaStencil => include_bytes!("allerta_stencil_subset.ttf"),
            Self::DejaVuSerif => include_bytes!("dejavu_serif_subset.ttf"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_each_font_when_reading_slug_then_roundtrip_through_from_slug() {
        for font in PlaqueFont::ALL {
            assert_eq!(PlaqueFont::from_slug(font.id_slug()), Some(font));
        }
    }

    #[test]
    fn given_unknown_slug_when_resolving_then_none() {
        assert_eq!(PlaqueFont::from_slug("comic-sans"), None);
        assert_eq!(PlaqueFont::from_slug(""), None);
    }

    #[test]
    fn given_default_when_reading_then_it_is_a_stencil_font() {
        assert!(PlaqueFont::default().has_stencil_gaps());
        assert!(!PlaqueFont::DejaVuSerif.has_stencil_gaps());
    }

    #[test]
    fn given_each_font_when_loading_data_then_embedded_subset_is_nonempty() {
        for font in PlaqueFont::ALL {
            assert!(!font.font_data().is_empty(), "{:?}", font);
        }
    }
}
