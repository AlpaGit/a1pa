//! Embedded assets. The app installs them with `Application::new().with_assets(alpaa_ui::Assets)`;
//! nothing is read from disk at runtime.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::brand::Brand;
use crate::icon::IconName;

/// Serves the icon set under `icons/<name>.svg`, and the providers' marks under
/// `brands/<name>.svg`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let icon = IconName::from_path(path).map(|icon| icon.svg());
        let svg = icon.or_else(|| Brand::from_path(path).map(|brand| brand.svg()));
        Ok(svg.map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let icons = IconName::ALL.iter().map(|icon| icon.path());
        let brands = Brand::ALL.iter().map(|brand| brand.path());
        // Built for the caller, which keeps the list.
        Ok(icons
            .chain(brands)
            .filter(|asset| asset.starts_with(path))
            .map(SharedString::new_static)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use gpui::AssetSource;

    use super::Assets;
    use crate::brand::Brand;
    use crate::icon::IconName;

    #[test]
    fn serves_every_icon_and_mark_and_nothing_else() {
        for icon in IconName::ALL {
            let bytes = Assets.load(icon.path()).unwrap().expect("icon is served");
            assert_eq!(&*bytes, icon.svg());
        }
        for brand in Brand::ALL {
            let bytes = Assets.load(brand.path()).unwrap().expect("mark is served");
            assert_eq!(&*bytes, brand.svg());
            assert_eq!(Brand::from_slug(brand.slug()), Some(*brand));
        }
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
        assert!(Assets.load("brands/missing.svg").unwrap().is_none());
        assert_eq!(Assets.list("icons/").unwrap().len(), IconName::ALL.len());
        assert_eq!(Assets.list("brands/").unwrap().len(), Brand::ALL.len());
    }
}
