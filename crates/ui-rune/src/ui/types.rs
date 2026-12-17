//! Type Properties (Edit Type in the Properties panel, and Find): the type of the selected element, a list to show another type of
//! its category, the fields of the type that can be typed in boxes and the rest as rows, and Apply. The state and what Apply does are
//! `app/types.rs`; this only draws. A refusal, or a field that is no number, is said under the rows.

use rune::{El, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit, Select, SelectAppearance, TextInput};

use crate::app::App;
use crate::framing;
use crate::lang::t;

/// The dialog's width, points.
const WIDTH: f32 = 560.0;

fn line(k: &Kit, name: &str, control: El) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(text(name.to_string()).font(k.ty.ui).color(k.c.text_base).w(140.0).mt(4.0))
        .child(control.grow(1.0))
}

/// The dialog's scrim and panel, when it is open.
pub fn dialog(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(d) = &s.dialogs.types else { return };
    let types = Select::new("type", &d.names)
        .label(t("Type").to_string())
        .current(Some(d.key.name.as_str()))
        .appearance(SelectAppearance::Field)
        .width(300.0)
        .open(d.open)
        .on_toggle(|s: &mut App| s.toggle_type_list())
        .on_close(|s: &mut App| s.close_type_list())
        .on_choose(|s: &mut App, name: &str, _: &mut Tx| {
            s.switch_type(name);
        })
        .build(k, layer);
    let mut rows = col().key("type-rows").w_full().padding(16.0).gap(10.0).child(line(k, t("Type"), types));
    for (i, f) in d.fields.iter().enumerate() {
        let input = TextInput::new(&f.edit)
            .label(f.name.clone())
            .width(None)
            .on_edit(move |s: &mut App| s.dialogs.type_edit(i))
            .on_submit(|s: &mut App, _: &mut Tx| {
                s.apply_type();
            })
            .build(k)
            .key(format!("type-field-{i}"));
        rows = rows.child(line(k, &f.name, input));
    }
    // What cannot be typed here (a wall's layers) is shown and left to the commands made for it.
    let special = ["framing", "framing_type", "layers", "sections"];
    for r in d.rows.iter().filter(|r| !d.fields.iter().any(|f| f.name == r.name) && !special.contains(&r.name.as_str())) {
        rows = rows.child(line(k, &r.name, text(r.value.clone()).font(k.ty.ui).color(k.c.text_muted).wrap().w_full().mt(4.0)));
    }
    // A Framing System type's one rule, with Edit, New and Delete.
    if let Some(rule) = &d.rule {
        let select = Select::new("type-rule", &rule.names)
            .label(t("Framing Rule").to_string())
            .current(Some(rule.current.as_str()))
            .appearance(SelectAppearance::Field)
            .width(300.0)
            .open(rule.open)
            .on_toggle(|s: &mut App| s.toggle_framing_list("rule"))
            .on_close(|s: &mut App| s.close_framing_list())
            .on_choose(|s: &mut App, name: &str, _: &mut Tx| s.choose_framing_rule(name))
            .build(k, layer);
        let buttons = row()
            .gap(6.0)
            .child(Button::new(t("Edit").to_string()).on_press(|s: &mut App| s.edit_framing_rule()).build(k).key("type-rule-edit"))
            .child(
                Button::new(t("New").to_string())
                    .on_press(|s: &mut App| {
                        s.new_framing_rule();
                    })
                    .build(k)
                    .key("type-rule-new"),
            )
            .child(Button::new(t("Delete").to_string()).on_press(|s: &mut App| s.delete_framing_rule()).build(k).key("type-rule-delete"));
        rows = rows.child(
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(text(t("Framing Rule")).font(k.ty.ui).color(k.c.text_base).w(140.0).mt(4.0))
                .child(col().grow(1.0).gap(6.0).child(select).child(buttons)),
        );
    }
    // A wall's, a floor's or a roof's Framing row and its layers.
    if let Some(f) = &d.framing {
        let any_framed = f.layers.iter().any(|l| l.framed);
        let can_frame = any_framed || f.layers.is_empty() || !f.current.is_empty();
        if !any_framed {
            rows = rows.child(
                text(t("Mark a structural layer Framed before choosing a framing type.").to_string())
                    .font(k.ty.caption())
                    .color(k.c.text_muted)
                    .wrap()
                    .w_full(),
            );
        }
        if can_frame {
            let mut options = vec![t("None").to_string()];
            options.extend(f.names.iter().cloned());
            let now = if f.current.is_empty() { t("None").to_string() } else { f.current.clone() };
            let select = Select::new("type-framing", &options)
                .label(t("Framing").to_string())
                .current(Some(now.as_str()))
                .appearance(SelectAppearance::Field)
                .width(300.0)
                .open(f.open)
                .on_toggle(|s: &mut App| s.toggle_framing_list("framing"))
                .on_close(|s: &mut App| s.close_framing_list())
                .on_choose(|s: &mut App, name: &str, _: &mut Tx| {
                    if name == t("None") {
                        s.choose_framing("");
                    } else {
                        s.choose_framing(name);
                    }
                })
                .build(k, layer);
            rows = rows.child(line(k, t("Framing"), select));
        }
        let mut table = col().w_full().gap(4.0);
        table = table.child(
            row()
                .gap(6.0)
                .child(text(t("Function")).font(k.ty.caption()).color(k.c.text_muted).w(110.0))
                .child(text(t("Material")).font(k.ty.caption()).color(k.c.text_muted).w(150.0))
                .child(text(t("Thickness")).font(k.ty.caption()).color(k.c.text_muted).w(90.0))
                .child(text(t("Framed")).font(k.ty.caption()).color(k.c.text_muted).w(70.0)),
        );
        for (i, layer) in f.layers.iter().enumerate() {
            let structural = layer.function.text.eq_ignore_ascii_case("structure");
            let framed = Checkbox::new(layer.framed).disabled(!structural).on_toggle(move |s: &mut App| s.toggle_layer_framed(i));
            let function = TextInput::new(&layer.function)
                .width(Some(110.0))
                .on_edit(move |s: &mut App| s.dialogs.type_layer_edit(i, 0))
                .build(k)
                .key(format!("type-layer-{i}-function"));
            let material = TextInput::new(&layer.material)
                .width(Some(150.0))
                .on_edit(move |s: &mut App| s.dialogs.type_layer_edit(i, 1))
                .build(k)
                .key(format!("type-layer-{i}-material"));
            let thickness = TextInput::new(&layer.thickness)
                .width(Some(90.0))
                .on_edit(move |s: &mut App| s.dialogs.type_layer_edit(i, 2))
                .build(k)
                .key(format!("type-layer-{i}-thickness"));
            table = table.child(
                row()
                    .gap(6.0)
                    .child(function)
                    .child(material)
                    .child(thickness)
                    .child(framed.build(k).key(format!("type-layer-{i}-framed"))),
            );
        }
        rows = rows.child(table);
    }
    // A Framing Rule's Sections by role, each with Insert Section.
    if let Some(sections) = &d.sections {
        let mut table = col().w_full().gap(4.0);
        table = table.child(
            row()
                .gap(6.0)
                .child(text(t("Role")).font(k.ty.caption()).color(k.c.text_muted).w(110.0))
                .child(text(t("Width")).font(k.ty.caption()).color(k.c.text_muted).w(80.0))
                .child(text(t("Depth")).font(k.ty.caption()).color(k.c.text_muted).w(80.0))
                .child(text(t("Plies")).font(k.ty.caption()).color(k.c.text_muted).w(50.0))
                .child(text(t("Plies Axis")).font(k.ty.caption()).color(k.c.text_muted).w(100.0))
                .child(text(t("Material")).font(k.ty.caption()).color(k.c.text_muted).w(120.0))
                .child(text(t("Density")).font(k.ty.caption()).color(k.c.text_muted).w(70.0)),
        );
        let labels: Vec<String> = framing::roles().into_iter().map(framing::role_label).collect();
        for (i, s) in sections.iter().enumerate() {
            let now = framing::role_label(&s.role);
            let role = Select::new(format!("type-section-role-{i}"), &labels)
                .current(Some(now.as_str()))
                .appearance(SelectAppearance::Field)
                .width(110.0)
                .open(d.section_open == Some(i))
                .on_toggle(move |app: &mut App| app.toggle_section_open(i))
                .on_close(|app: &mut App| app.close_section_lists())
                .on_choose(move |app: &mut App, label: &str, _: &mut Tx| {
                    if let Some(role) = framing::roles().into_iter().find(|r| framing::role_label(r) == label) {
                        app.choose_section_role(i, role);
                    }
                })
                .build(k, layer);
            let width = TextInput::new(&s.width)
                .width(Some(80.0))
                .on_edit(move |app: &mut App| app.dialogs.type_section_edit(i, 0))
                .build(k)
                .key(format!("type-section-{i}-width"));
            let depth = TextInput::new(&s.depth)
                .width(Some(80.0))
                .on_edit(move |app: &mut App| app.dialogs.type_section_edit(i, 1))
                .build(k)
                .key(format!("type-section-{i}-depth"));
            let plies = TextInput::new(&s.plies)
                .width(Some(50.0))
                .on_edit(move |app: &mut App| app.dialogs.type_section_edit(i, 2))
                .build(k)
                .key(format!("type-section-{i}-plies"));
            let axis = Select::new(format!("type-section-axis-{i}"), &[t("Width").to_string(), t("Depth").to_string()])
                .current(Some(if s.plies_axis == "depth" { t("Depth") } else { t("Width") }))
                .appearance(SelectAppearance::Field)
                .width(100.0)
                .open(d.axis_open == Some(i))
                .on_toggle(move |app: &mut App| app.toggle_axis_open(i))
                .on_close(|app: &mut App| app.close_section_lists())
                .on_choose(move |app: &mut App, label: &str, _: &mut Tx| app.choose_plies_axis(i, label))
                .build(k, layer);
            let material = TextInput::new(&s.material)
                .width(Some(120.0))
                .on_edit(move |app: &mut App| app.dialogs.type_section_edit(i, 4))
                .build(k)
                .key(format!("type-section-{i}-material"));
            let density = TextInput::new(&s.density)
                .width(Some(70.0))
                .on_edit(move |app: &mut App| app.dialogs.type_section_edit(i, 3))
                .build(k)
                .key(format!("type-section-{i}-density"));
            let remove = Button::new("\u{00d7}")
                .on_press(move |app: &mut App| app.remove_section(i))
                .build(k)
                .key(format!("type-section-{i}-remove"));
            table = table.child(
                row().gap(6.0).child(role).child(width).child(depth).child(plies).child(axis).child(material).child(density).child(remove),
            );
        }
        table = table
            .child(Button::new(t("Insert Section").to_string()).on_press(|s: &mut App| s.add_section()).build(k).key("type-section-add"));
        rows = rows.child(table);
    }
    let mut status = col().key("type-status").w_full().px(16.0).gap(8.0);
    if let Some(why) = &d.error {
        status = status.child(text(why.clone()).key("type-error").font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    } else if d.done {
        status = status.child(text(t("Applied").to_string()).key("type-done").font(k.ty.ui).color(k.c.text_muted));
    }
    let footer = row()
        .key("type-footer")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .justify_end()
        .child(Button::new(t("Close").to_string()).on_press(|s: &mut App| s.close_type()).build(k).key("type-close"))
        .child(
            Button::new(t("Apply").to_string())
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut App| {
                    s.apply_type();
                })
                .build(k)
                .key("type-apply"),
        );
    let title = match d.key.category.as_str() {
        "framingsystem" => t("Framing System Type").to_string(),
        "framing" => t("Framing Rule").to_string(),
        _ => t("Type Properties").to_string(),
    };
    Dialog::new("types", title)
        .description(format!("{}: {}", d.key.category, d.key.name))
        .width(WIDTH)
        .fit()
        .open(true)
        .on_close(|s: &mut App| s.close_type())
        .child(rows.shrink().min_h(0.0).scroll(ScrollSpec::default()))
        .child(status)
        .child(footer)
        .build(k, layer);
}
