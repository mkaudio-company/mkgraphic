//! Font handling and text metrics.

use std::path::Path;
use std::sync::OnceLock;

/// Font weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontWeight {
    Thin,
    ExtraLight,
    Light,
    #[default]
    Regular,
    Medium,
    SemiBold,
    Bold,
    ExtraBold,
    Black,
}

impl FontWeight {
    /// Returns the numeric weight value (100-900).
    pub fn value(&self) -> u16 {
        match self {
            FontWeight::Thin => 100,
            FontWeight::ExtraLight => 200,
            FontWeight::Light => 300,
            FontWeight::Regular => 400,
            FontWeight::Medium => 500,
            FontWeight::SemiBold => 600,
            FontWeight::Bold => 700,
            FontWeight::ExtraBold => 800,
            FontWeight::Black => 900,
        }
    }
}

/// Font style (normal or italic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
    Oblique,
}

/// Font stretch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontStretch {
    UltraCondensed,
    ExtraCondensed,
    Condensed,
    SemiCondensed,
    #[default]
    Normal,
    SemiExpanded,
    Expanded,
    ExtraExpanded,
    UltraExpanded,
}

/// A font descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Font {
    family: String,
    weight: FontWeight,
    style: FontStyle,
    stretch: FontStretch,
}

impl Font {
    /// Creates a new font with the given family name.
    pub fn new(family: impl Into<String>) -> Self {
        Self {
            family: family.into(),
            weight: FontWeight::default(),
            style: FontStyle::default(),
            stretch: FontStretch::default(),
        }
    }

    /// Creates a font with the default sans-serif family.
    pub fn sans_serif() -> Self {
        Self::new("sans-serif")
    }

    /// Creates a font with the default serif family.
    pub fn serif() -> Self {
        Self::new("serif")
    }

    /// Creates a font with a monospace family.
    pub fn monospace() -> Self {
        Self::new("monospace")
    }

    /// Returns the font family name.
    pub fn family(&self) -> &str {
        &self.family
    }

    /// Returns the font weight.
    pub fn weight(&self) -> FontWeight {
        self.weight
    }

    /// Sets the font weight.
    pub fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    /// Returns the font style.
    pub fn style(&self) -> FontStyle {
        self.style
    }

    /// Sets the font style.
    pub fn with_style(mut self, style: FontStyle) -> Self {
        self.style = style;
        self
    }

    /// Returns the font stretch.
    pub fn stretch(&self) -> FontStretch {
        self.stretch
    }

    /// Sets the font stretch.
    pub fn with_stretch(mut self, stretch: FontStretch) -> Self {
        self.stretch = stretch;
        self
    }

    /// Returns a bold variant of this font.
    pub fn bold(self) -> Self {
        self.with_weight(FontWeight::Bold)
    }

    /// Returns an italic variant of this font.
    pub fn italic(self) -> Self {
        self.with_style(FontStyle::Italic)
    }
}

impl Default for Font {
    fn default() -> Self {
        Self::sans_serif()
    }
}

/// Points the generic families to fonts that are installed. By default they
/// have names such as Arial, or the first choice of the fontconfig files,
/// which many Linux systems lack; no text would be drawn then.
fn resolve_generic_families(db: &mut fontdb::Database) {
    use fontdb::{Database, Family};

    type SetFamily = fn(&mut Database, String);
    let sans = ["DejaVu Sans", "Noto Sans", "Liberation Sans", "Ubuntu"];
    let serif = ["DejaVu Serif", "Noto Serif", "Liberation Serif"];
    let mono = ["DejaVu Sans Mono", "Noto Sans Mono", "Liberation Mono"];
    let families: [(Family, &[&str], SetFamily); 5] = [
        (Family::SansSerif, &sans, Database::set_sans_serif_family),
        (Family::Serif, &serif, Database::set_serif_family),
        (Family::Monospace, &mono, Database::set_monospace_family),
        (Family::Cursive, &[], Database::set_cursive_family),
        (Family::Fantasy, &[], Database::set_fantasy_family),
    ];
    for (family, candidates, set_family) in families {
        if is_installed(db, family) {
            continue;
        }
        let known = candidates
            .iter()
            .find(|name| is_installed(db, Family::Name(name)))
            .map(|name| name.to_string());
        let monospaced = family == Family::Monospace;
        let any = || {
            db.faces()
                .filter(|face| face.style == fontdb::Style::Normal)
                .find(|face| face.monospaced == monospaced)
                .and_then(|face| Some(face.families.first()?.0.clone()))
        };
        // Sans-serif comes first, so the others can take the same font.
        let sans_serif = || {
            is_installed(db, Family::SansSerif)
                .then(|| db.family_name(&Family::SansSerif).to_string())
        };
        let name = match family {
            Family::SansSerif | Family::Monospace => known.or_else(any).or_else(sans_serif),
            _ => known.or_else(sans_serif),
        };
        if let Some(name) = name {
            set_family(db, name);
        }
    }
}

fn is_installed(db: &fontdb::Database, family: fontdb::Family) -> bool {
    let query = fontdb::Query {
        families: &[family],
        ..Default::default()
    };
    db.query(&query).is_some()
}

/// A font database for managing loaded fonts.
pub struct FontDatabase {
    db: fontdb::Database,
}

impl FontDatabase {
    /// Creates a new empty font database.
    pub fn new() -> Self {
        Self {
            db: fontdb::Database::new(),
        }
    }

    /// Creates a font database with system fonts loaded.
    pub fn with_system_fonts() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        resolve_generic_families(&mut db);
        Self { db }
    }

    /// Returns the system fonts, which are loaded once for the whole process.
    pub fn system() -> &'static Self {
        static SYSTEM: OnceLock<FontDatabase> = OnceLock::new();
        SYSTEM.get_or_init(Self::with_system_fonts)
    }

    /// Loads a font from a file.
    pub fn load_font_file(&mut self, path: impl AsRef<Path>) -> Result<(), std::io::Error> {
        let data = std::fs::read(path)?;
        self.db.load_font_data(data);
        Ok(())
    }

    /// Loads a font from memory.
    pub fn load_font_data(&mut self, data: Vec<u8>) {
        self.db.load_font_data(data);
    }

    /// Returns the number of loaded font faces.
    pub fn len(&self) -> usize {
        self.db.len()
    }

    /// Returns true if no fonts are loaded.
    pub fn is_empty(&self) -> bool {
        self.db.is_empty()
    }

    /// Returns the underlying fontdb database.
    pub fn inner(&self) -> &fontdb::Database {
        &self.db
    }

    /// Returns a mutable reference to the underlying fontdb database.
    pub fn inner_mut(&mut self) -> &mut fontdb::Database {
        &mut self.db
    }
}

impl Default for FontDatabase {
    fn default() -> Self {
        Self::with_system_fonts()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_font_creation() {
        let font = Font::new("Helvetica").bold().italic();
        assert_eq!(font.family(), "Helvetica");
        assert_eq!(font.weight(), FontWeight::Bold);
        assert_eq!(font.style(), FontStyle::Italic);
    }

    #[test]
    fn generic_families_are_installed_fonts() {
        use fontdb::Family;

        let mut db = FontDatabase::system().inner().clone();
        if db.is_empty() {
            eprintln!("skipping: no fonts installed on this system");
            return;
        }
        let missing = "Not An Installed Font";
        db.set_sans_serif_family(missing);
        db.set_serif_family(missing);
        db.set_monospace_family(missing);
        db.set_cursive_family(missing);
        db.set_fantasy_family(missing);
        resolve_generic_families(&mut db);
        for family in [
            Family::SansSerif,
            Family::Serif,
            Family::Monospace,
            Family::Cursive,
            Family::Fantasy,
        ] {
            assert!(is_installed(&db, family), "{family:?}");
        }
    }

    #[test]
    fn test_font_weight_values() {
        assert_eq!(FontWeight::Regular.value(), 400);
        assert_eq!(FontWeight::Bold.value(), 700);
    }
}
