//! `Entry` values to native tray-icon menu items.

use skein_tray::menu::Entry;
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu, accelerator::Accelerator};

/// Builds the native menu for `entries`.
pub fn menu(entries: &[Entry]) -> Result<Menu, tray_icon::menu::Error> {
    let menu = Menu::new();
    for entry in entries {
        match entry {
            Entry::Label(text) => menu.append(&MenuItem::new(text, false, None::<Accelerator>))?,
            Entry::Separator => menu.append(&PredefinedMenuItem::separator())?,
            Entry::Item { action, text } => {
                menu.append(&MenuItem::with_id(
                    action.as_id(),
                    text,
                    true,
                    None::<Accelerator>,
                ))?;
            }
            Entry::Submenu { text, entries } => {
                let sub = Submenu::new(text, true);
                fill(&sub, entries)?;
                menu.append(&sub)?;
            }
        }
    }
    Ok(menu)
}

fn fill(sub: &Submenu, entries: &[Entry]) -> Result<(), tray_icon::menu::Error> {
    for entry in entries {
        match entry {
            Entry::Label(text) => sub.append(&MenuItem::new(text, false, None::<Accelerator>))?,
            Entry::Separator => sub.append(&PredefinedMenuItem::separator())?,
            Entry::Item { action, text } => {
                sub.append(&MenuItem::with_id(
                    action.as_id(),
                    text,
                    true,
                    None::<Accelerator>,
                ))?;
            }
            Entry::Submenu { text, entries } => {
                let inner = Submenu::new(text, true);
                fill(&inner, entries)?;
                sub.append(&inner)?;
            }
        }
    }
    Ok(())
}
