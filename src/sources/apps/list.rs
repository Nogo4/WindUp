//! The "Applications" shell folder: what the Start menu lists under "All apps", classic
//! programs and Store apps alike.

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

use crate::model::App;
use crate::sources::ImageStore;
use crate::sources::icon::Encoder;

/// Every icon is added to `images`: the caller releases them when the list is replaced. Without
/// `icons`, only the names are read, which is much faster.
pub fn read(icons: Option<(&Encoder, &ImageStore)>) -> windows::core::Result<Vec<App>> {
    let folder: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)? };
    let items: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems)? };
    let mut apps = Vec::new();
    loop {
        let mut item = [None];
        let mut fetched = 0;
        unsafe { items.Next(&mut item, Some(&mut fetched))? };
        let [Some(item)] = item else { break };
        if fetched == 0 {
            break;
        }
        // An entry that cannot be read is skipped, not the whole list.
        let (Ok(id), Ok(name)) = (
            display_name(&item, SIGDN_PARENTRELATIVEPARSING),
            display_name(&item, SIGDN_NORMALDISPLAY),
        ) else {
            continue;
        };
        let icon = icons.and_then(|(encoder, images)| {
            let icon = encoder
                .icon(&item)
                .inspect_err(|e| log::debug!("icon of {name}: {e}"))
                .ok()?;
            Some(images.add(icon))
        });
        apps.push(App { id, name, icon });
    }
    sort(&mut apps);
    Ok(apps)
}

fn display_name(item: &IShellItem, kind: SIGDN) -> windows::core::Result<String> {
    unsafe {
        let name = item.GetDisplayName(kind)?;
        let text = name.to_string();
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(text?)
    }
}

/// By name as a person reads it, then by id so that the order never depends on Windows'.
fn sort(apps: &mut [App]) {
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str) -> App {
        App {
            id: id.into(),
            name: name.into(),
            icon: None,
        }
    }

    #[test]
    fn sorts_by_name_ignoring_case() {
        let mut apps = [
            app("c", "calculatrice"),
            app("b", "Blender"),
            app("a", "Blender"),
        ];
        sort(&mut apps);
        assert_eq!(
            apps,
            [
                app("a", "Blender"),
                app("b", "Blender"),
                app("c", "calculatrice")
            ]
        );
    }
}
