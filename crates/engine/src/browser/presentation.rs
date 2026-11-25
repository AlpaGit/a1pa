//! Current per-tab choices are shared with every viewer and change only after CDP succeeds.

use serde_json::json;

use super::answer::Tab;
use super::interface::Picture;
use super::{Browser, CdpError};

pub(super) struct Presentation {
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub zoom: f64,
    /// 0 follows the system, 1 is light, 2 is dark, as on the wire.
    pub appearance: u8,
    pub picture: Picture,
    /// Viewer leases make show/hide idempotent and independent across front ends.
    pub viewers: std::collections::HashMap<String, tokio::time::Instant>,
    pub recording: Option<super::recording::Capture>,
    pub saving_recording: bool,
    /// The browser closed the page without a1pa: the user closed it in their own browser.
    pub closed: bool,
}

impl Default for Presentation {
    fn default() -> Self {
        Self {
            title: String::new(),
            url: String::new(),
            loading: false,
            zoom: 1.,
            appearance: 0,
            picture: Picture::default(),
            viewers: std::collections::HashMap::new(),
            recording: None,
            saving_recording: false,
            closed: false,
        }
    }
}

pub(super) fn appearance_number(scheme: &str) -> Option<u8> {
    match scheme {
        "" => Some(0),
        "light" => Some(1),
        "dark" => Some(2),
        _ => None,
    }
}

fn appearance_value(number: u8) -> &'static str {
    match number {
        1 => "light",
        2 => "dark",
        _ => "",
    }
}

impl Browser {
    pub(super) async fn set_tab_zoom(&self, tab: &Tab, factor: f64) -> Result<(), CdpError> {
        if !factor.is_finite() || !(0.25..=5.).contains(&factor) {
            return Err(CdpError::Said("Invalid page zoom.".into()));
        }
        self.on(
            &tab.page,
            "Emulation.setPageScaleFactor",
            json!({"pageScaleFactor":factor}),
        )
        .await?;
        tab.presentation.lock().zoom = factor;
        Ok(())
    }

    pub(super) async fn set_tab_appearance(
        &self,
        tab: &Tab,
        appearance: u8,
    ) -> Result<(), CdpError> {
        self.on(&tab.page,"Emulation.setEmulatedMedia",json!({"features":[{"name":"prefers-color-scheme","value":appearance_value(appearance)}]})).await?;
        tab.presentation.lock().appearance = appearance;
        Ok(())
    }
}
