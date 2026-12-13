//! Session-only tab names and a remembered PDF export policy.
use crate::VectorcraftApp;
use craft::pdf::cos::{self, Document, ObjRef, Object};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Policy {
    Original,
    Clear,
    VectorCraft,
}

#[derive(Clone, Debug)]
pub(crate) enum Dialog {
    Menu(u64, String, egui::Pos2),
    Name(u64, String, bool),
    Settings(Policy),
    Password(u64),
    Error(String),
}

pub(crate) fn rename(app: &mut VectorcraftApp, index: usize, at: Option<egui::Pos2>) {
    if let Some(d) = app.session.documents().get(index) {
        let name = d.tab_alias.clone().unwrap_or_else(|| d.title());
        app.ui.quick_dialog = Some(match at {
            Some(pos) => Dialog::Menu(d.uid, name, pos),
            None => Dialog::Name(d.uid, name, true),
        });
    }
}

pub(crate) fn start(app: &mut VectorcraftApp, password: Option<&str>) {
    if app.ui.quick_dialog.is_some() || crate::panel_docking::modal_window_up(app) {
        return;
    }
    let Some(policy) = app.ui.quick_pdf else {
        app.status(tl!("Confirm export settings before using F12.").to_string());
        return;
    };
    if let Err(e) = export(app, policy, password) {
        app.ui.quick_dialog = Some(Dialog::Error(e));
    }
}

fn export(app: &mut VectorcraftApp, policy: Policy, password: Option<&str>) -> Result<(), String> {
    let d = app.session.active().ok_or(tl!("No document is open."))?;
    let uid = d.uid;
    let path =
        [d.links_from.as_ref(), d.imported_from.as_ref(), d.path.as_ref()].into_iter().flatten().find(|p| p.to_ascii_lowercase().ends_with(".pdf"));
    let source = if policy == Policy::Original {
        let path = path.ok_or(tl!("Open the original PDF first."))?;
        vectorcraft_engine::file_access::check_read(path)?;
        let bytes = app.services.read.as_ref().ok_or("no file reader")?(path)?;
        match Document::open_with_password(bytes.into(), password) {
            Ok(doc) if doc.permissions().is_some_and(|p| !p.modify()) => return Err(tl!("The PDF does not allow changes.").into()),
            Ok(doc) => Some(doc),
            Err(cos::CosError::NeedsPassword | cos::CosError::WrongPassword) => {
                app.ui.quick_dialog = Some(Dialog::Password(uid));
                return Ok(());
            }
            Err(e) => return Err(e.to_string()),
        }
    } else {
        None
    };
    let at = app.session.journal.len();
    let mut result = app.session.execute("document.exportPdf", &serde_json::json!({})).map_err(|e| e.to_string())?;
    let _ = app.session.take_back_journaled(at, "document.exportPdf");
    let raw = crate::io::export::take_output(&mut result)?;
    let bytes = match policy {
        Policy::VectorCraft => raw,
        _ => rewrite(raw, source).map_err(|e| e.to_string())?,
    };
    crate::io::target_path(app, None, "pdf", move |app, picked| {
        let canonical = std::fs::canonicalize(&picked).ok();
        if app.session.documents().iter().any(|d| {
            [d.path.as_deref(), d.links_from.as_deref(), d.imported_from.as_deref()]
                .into_iter()
                .flatten()
                .any(|p| craft::platform::open::same_file(std::path::Path::new(p), std::path::Path::new(&picked), canonical.as_deref()))
        }) {
            return Err(tl!("Choose a different file to protect the open document.").into());
        }
        crate::io::write_reporting(app, &picked, &bytes)?;
        crate::io::report_saved(app, &picked, &result);
        Ok(serde_json::json!({"path":picked}))
    })?;
    Ok(())
}

// Keep the original security handler, ID, Info and XMP. Replace the catalog with
// the newly rendered one, then let a full save discard all unreachable old pages.
fn rewrite(raw: Vec<u8>, source: Option<Document>) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut rendered = Document::open(raw.into())?;
    let root = rendered.root().ok_or("Missing PDF catalog")?;
    rendered.update_dict(root, |d| {
        d.remove(b"Metadata");
    })?;
    rendered.trailer_mut().remove(b"Info");
    let Some(mut dest) = source else {
        rendered.require_full_save_with_new_id();
        return Ok(cos::write_full(&rendered, &cos::SaveOptions::default())?);
    };
    let old = dest.root().ok_or("Missing source catalog")?;
    let metadata = dest.get(old).as_dict().ok_or("Invalid source catalog")?.get(b"Metadata").cloned();
    if rendered.version() > dest.version() {
        dest.set_version(rendered.version());
    }
    let mut refs = BTreeMap::new();
    for (r, obj) in rendered.scan_objects_checked() {
        obj?;
        refs.insert(r, dest.add(Object::Null));
    }
    for (&from, &to) in &refs {
        let mut obj = (*rendered.get(from)).clone();
        remap(&mut obj, &refs)?;
        dest.set(to, obj);
    }
    let new = *refs.get(&root).ok_or("Missing exported catalog")?;
    if let Some(xmp) = metadata {
        dest.update_dict(new, |d| d.set(b"Metadata".to_vec(), xmp))?;
    }
    dest.trailer_mut().set(b"Root".to_vec(), Object::Ref(new));
    let output = cos::write_full(&dest, &cos::SaveOptions::default())?;
    let check = dest.open_with_same_credentials(std::sync::Arc::new(output.clone()))?;
    if check.security().is_some() != dest.security().is_some() {
        return Err("PDF encryption mismatch".into());
    }
    Ok(output)
}

fn remap(obj: &mut Object, refs: &BTreeMap<ObjRef, ObjRef>) -> Result<(), &'static str> {
    match obj {
        Object::Ref(r) => *r = *refs.get(r).ok_or("Missing exported PDF object")?,
        Object::Array(a) => {
            for v in a {
                remap(v, refs)?;
            }
        }
        Object::Dict(d) | Object::Stream(cos::Stream { dict: d, .. }) => {
            let keys: Vec<_> = d.iter().map(|(k, _)| k.clone()).collect();
            for k in keys {
                if let Some(v) = d.get_mut(&k) {
                    remap(v, refs)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn show(app: &mut VectorcraftApp, ctx: &egui::Context) {
    let Some(mut dialog) = app.ui.quick_dialog.take() else { return };
    let id = egui::Id::unique("vectornohelp.dialog");
    if let Dialog::Menu(uid, name, pos) = &dialog {
        let out = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(*pos)
            .show(ctx, |ui| egui::Frame::popup(ui.style()).show(ui, |ui| ui.button(tl!("Rename")).clicked()).inner);
        if out.inner {
            app.ui.quick_dialog = Some(Dialog::Name(*uid, name.clone(), true));
        } else if !(out.response.clicked_elsewhere() && ctx.input(|i| i.pointer.primary_clicked()))
            && !ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            app.ui.quick_dialog = Some(dialog);
        }
        return;
    }
    let mut done = false;
    let mut cancel = false;
    let mut secret = ctx.data_mut(|m| m.remove_temp::<String>(id)).unwrap_or_default();
    let out = egui::Modal::new(id).show(ctx, |ui| {
        ui.set_min_width(300.);
        ui.set_max_width(420.);
        let mut valid = true;
        match &mut dialog {
            Dialog::Name(_, name, first) => {
                ui.heading(tl!("Rename Tab"));
                let field = ui.text_edit_singleline(name);
                if *first {
                    field.request_focus();
                    *first = false;
                }
                valid = !name.trim().is_empty();
                done = valid && field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            }
            Dialog::Settings(choice) => {
                ui.heading(tl!("Quick Export Settings"));
                ui.label(tl!("PDF metadata"));
                ui.radio_value(choice, Policy::Original, tl!("Keep original PDF metadata and encryption"));
                ui.radio_value(choice, Policy::Clear, tl!("Remove document metadata"));
                ui.radio_value(choice, Policy::VectorCraft, tl!("Use VectorCraft metadata"));
                if *choice != Policy::Original {
                    ui.label(tl!("The exported copy will not be encrypted."));
                }
            }
            Dialog::Password(_) => {
                ui.heading(tl!("Enter the original PDF password"));
                ui.add(egui::TextEdit::singleline(&mut secret).password(true));
            }
            Dialog::Error(e) => {
                ui.label(e.as_str());
            }
            Dialog::Menu(..) => {}
        }
        ui.separator();
        ui.horizontal(|ui| {
            if !matches!(dialog, Dialog::Error(_)) {
                cancel = ui.button(tl!("Cancel")).clicked();
            }
            done |= ui.add_enabled(valid, egui::Button::new(tl!("OK"))).clicked();
        });
    });
    if cancel || out.should_close() {
        return;
    }
    if !done {
        if matches!(dialog, Dialog::Password(_)) {
            ctx.data_mut(|m| m.insert_temp(id, secret));
        }
        app.ui.quick_dialog = Some(dialog);
        return;
    }
    match dialog {
        Dialog::Settings(choice) => app.ui.quick_pdf = Some(choice),
        Dialog::Name(uid, name, _) => {
            if let Some(doc) = app.session.document_mut(uid) {
                doc.tab_alias = Some(name.trim().to_owned());
            }
        }
        Dialog::Password(uid) if app.session.active().is_some_and(|d| d.uid == uid) => start(app, Some(&secret)),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
