use std::cell::RefCell;
use std::rc::Rc;

use mlua::Result;
use serde_json::{Value as Json, json};
use vmate_domain::ui_ir::{
    AnimSource, DrawDash, DrawOp, DrawPoint, DrawUnit, HostEffect, KNOWN_ICONS, ThemeEnv,
    ThemeParamVal, Tone, UiAction, UiEvent, UiFrame, UiNode, UiNodeKind, UiOp, UiSlot,
    validate_frame,
};
use vmate_script::ui::{
    ScreenCtx, ScreenHost, ScriptKvStore, apply_frame, build_theme, diff_frames,
    install_ui_globals, list_screen_meta, list_theme_meta,
};
use vmate_script::{Capabilities, FixedClock, PackSource, TracingSink, Vm, VmProfile};

fn vm(pack: PackSource, store: Option<Rc<RefCell<ScriptKvStore>>>) -> Result<Vm> {
    Vm::with_setup(
        VmProfile::Ui,
        FixedClock(0),
        Capabilities::default(),
        pack,
        TracingSink::default(),
        |lua| install_ui_globals(lua, store),
    )
}

fn screen(body: &str) -> Result<ScreenHost> {
    let mut pack = PackSource::default();
    pack.insert(
        "test.luau",
        format!(
            r#"
        return screen({{
            id="marks", title="Marks", icon="book-open", group="academics", pages={{"marks"}},
            init=function(ctx) return {{n=0}} end,
            update=function(s,e,ctx) return s,nil end,
            view=function(s,ctx) {body} end,
        }})
    "#
        ),
    )?;
    ScreenHost::from_pack(pack, FixedClock(0), None)
}

fn render(body: &str) -> Result<UiFrame> {
    let mut host = screen(body)?;
    let (meta, frame) = host.mount(42, "test", ScreenCtx::default())?;
    assert_eq!(meta.id, "marks");
    assert_eq!(host.pages()?, ["marks"]);
    assert_eq!((frame.mount_id, frame.rev, frame.base_rev), (42, 1, 0));
    assert_eq!(host.resync(), frame);
    Ok(frame)
}

fn nodes(frame: &UiFrame) -> impl Iterator<Item = &UiNode> {
    frame.ops.iter().filter_map(|op| match op {
        UiOp::Put { node, .. } => Some(node),
        _ => None,
    })
}

#[test]
fn page_controls_slots_and_drawing() -> Result<()> {
    let frame = render(
        r#"
        return ui.page({page="marks",trailing={false, ui.icon_button({icon="plus",label="Add",on_press="add"})}},{
          ui.connected_choice({options={{id="one",label="One"},{id="two",label="Two"}},
              selected="one", pager="tabs", on_select="pick"}),
          ui.pager({key="tabs",selected="one"},{
            ui.section_card({key="one",title="Score",trailing=ui.badge({label="New"})},{
              ui.group_item({title="CAT",lead=ui.icon({icon="book"}),
                trailing=ui.toggle({label="Show",on=true,on_change="show"}),
                below=ui.text_field({label="Notes",value="",on_change={name="edit",arg="cat"}})}),
              false, ui.button({label="Save",on_press="save"}),
            }),
            ui.draw({key="two",aspect=1,recipe={layers={
              draw.line({from={x=0,y=0},to={x=1,y=1},anims={
                 {prop="trim",source={type="time",period_ms=500},from=0,to=1}}}),
            }}}),
          }),
        })
    "#,
    )?;
    validate_frame(&frame).unwrap();
    assert_eq!(nodes(&frame).count(), 12);
    let mut slots = Vec::new();
    for node in nodes(&frame) {
        let slot = match &node.kind {
            UiNodeKind::Page { page, .. } => {
                assert_eq!(page.as_deref(), Some("marks"));
                UiSlot::Content
            }
            UiNodeKind::ConnectedChoice { options, pager, .. } => {
                assert_eq!(options.len(), 2);
                assert_eq!(pager.as_deref(), Some("tabs"));
                UiSlot::Content
            }
            UiNodeKind::Pager { selected, .. } => {
                assert_eq!(selected, "one");
                UiSlot::Content
            }
            UiNodeKind::SectionCard { .. } | UiNodeKind::GroupItem { .. } => UiSlot::Content,
            UiNodeKind::Badge { .. }
            | UiNodeKind::IconButton { .. }
            | UiNodeKind::Toggle { .. } => UiSlot::Trailing,
            UiNodeKind::Icon { .. } => UiSlot::Lead,
            UiNodeKind::TextField { on_change, .. } => {
                assert_eq!(on_change.arg.as_deref(), Some("cat"));
                UiSlot::Below
            }
            UiNodeKind::Button { on_press, .. } => {
                assert_eq!(
                    on_press,
                    &UiAction {
                        name: "save".into(),
                        arg: None
                    }
                );
                UiSlot::Content
            }
            UiNodeKind::Draw { recipe, .. } => {
                assert!(matches!(recipe.layers[0].op, DrawOp::Line { .. }));
                assert_eq!(
                    recipe.layers[0].anims[0].source,
                    AnimSource::Time { period_ms: 500 }
                );
                UiSlot::Content
            }
            other => panic!("unexpected node {other:?}"),
        };
        assert_eq!(node.slot, slot);
        slots.push(slot);
    }
    assert_eq!(slots.iter().filter(|s| **s == UiSlot::Trailing).count(), 3);
    assert!(
        frame
            .ops
            .iter()
            .any(|op| matches!(op,UiOp::Children{id,ids} if *id==frame.root && ids.len()==3))
    );
    Ok(())
}

#[test]
fn keyed_edits_round_trip_and_preserve_unmodified_subtrees() -> Result<()> {
    let mut host = screen(
        r#"
        local rows={}
        for _,k in ctx.settings.keys do
            table.insert(rows,ui.row({key=k},{ui.text({text=k..(ctx.settings[k] or "")})}))
        end
        return ui.lazy_list({},rows)
    "#,
    )?;
    let mut prev = host
        .mount(8, "test", json!({"settings":{"keys":["a","b"]}}))?
        .1;
    for (settings, puts, children, removes) in [
        (json!({"keys":["b","a"]}), 0, 1, 0),
        (json!({"keys":["b","c","a"]}), 2, 2, 0),
        (json!({"keys":["b","a"]}), 0, 1, 2),
        (json!({"keys":["b","a"],"a":"!"}), 1, 0, 0),
        (json!({"keys":[]}), 0, 1, 4),
    ] {
        let patch = host.update_ctx(json!({"settings":settings}))?.unwrap();
        let next = host.resync();
        assert_eq!(patch, diff_frames(&prev, &next, 8, prev.rev + 1));
        assert_eq!(nodes(&patch).count(), puts);
        assert_eq!(
            patch
                .ops
                .iter()
                .filter(|op| matches!(op, UiOp::Children { .. }))
                .count(),
            children
        );
        assert_eq!(
            patch
                .ops
                .iter()
                .filter(|op| matches!(op, UiOp::Remove { .. }))
                .count(),
            removes
        );
        assert_eq!(apply_frame(&prev, &patch)?, next);
        assert!(apply_frame(&next, &patch).is_err());
        prev = next;
    }
    assert!(host.update_ctx(json!({"settings":{"keys":[]}}))?.is_none());
    assert_eq!(host.resync(), prev);
    let empty = diff_frames(&prev, &prev, 8, prev.rev + 1);
    assert!(empty.ops.is_empty());
    let mut next = prev.clone();
    next.rev += 1;
    assert_eq!(apply_frame(&prev, &empty)?, next);
    Ok(())
}

#[test]
fn rejects_bad_trees_and_recipes() {
    for body in [
        r#"return ui.text({text="x",emphasised=true})"#,
        r#"return ui.unknown({})"#,
        r#"return ui.button({label="x",on_press={name="x",args="typo"}})"#,
        r#"return ui.page({},{ui.text({key="x",text="a"}),ui.text({key="x",text="b"})})"#,
        r#"return ui.pager({selected="a"},{ui.text({text="a"})})"#,
        r#"return ui.row({},{ui.text({text="x"}),typo=true})"#,
        r#"return ui.text({text="x",below=ui.text({text="y"})})"#,
        r#"return ui.text({text=string.rep("a",2001)})"#,
        r#"return ui.row({},table.create(1500,ui.text({text="x"})))"#,
        r#"local x=ui.text({text="x"}) for i=1,24 do x=ui.column({},{x}) end return x"#,
        r#"return ui.draw({aspect=1,recipe={layers={draw.lines({count=513})}}})"#,
        r#"return ui.draw({aspect=1,recipe={layers={draw.gradient({stops={}})}}})"#,
        r#"return ui.draw({aspect=1,recipe={layers={draw.circle({x=0,y=0,r=1,colour="lab"})}}})"#,
        r#"return ui.draw({aspect=0/0,recipe={layers={}}})"#,
        r#"return ui.icon({icon="check-circle"})"#,
        r#"return ui.badge({label="x",icon="life-buoy"})"#,
        r#"return ui.status_chip({label="x"})"#,
        r#"return ui.col({},{})"#,
        r#"return ui.draw({aspect=1,recipe={layers={draw.circle({x=0,y=0,r=1,dash="dotted"})}}})"#,
        r#"return ui.draw({aspect=1,recipe={layers={draw.lines({count=3,pitch_dp=0})}}})"#,
    ] {
        assert!(render(body).is_err(), "accepted {body}");
    }
}

#[test]
fn state_effects_failure_and_remount() -> Result<()> {
    let mut pack = PackSource::default();
    pack.insert("counter.luau",r#"
        return screen({
          id="counter",title="Count",icon="plus",group="tools",
          init=function(ctx) assert(ctx.item==nil) return {count=0} end,
          reduce=function(s,e,ctx)
            assert(e.type=="action" and e.action.arg==nil)
            s.count+=1
            if e.action.name=="fail" then s.count=-1 end
            return s,{{type="toast",title="Saved",tone="success"},{type="refresh_page",page="marks",args={}}}
          end,
          render=function(s,ctx)
            if s.count<0 then return ui.text({bad=true}) end
            return ui.text({text=tostring(math.floor(s.count/2))})
          end
        })
    "#)?;
    let vm = vm(pack.clone(), None)?;
    let listed = list_screen_meta(&vm, ["counter"])?;
    let mut host = ScreenHost::new(vm);
    let ctx = ScreenCtx::default();
    let (meta, first) = host.mount(5, "counter", &ctx)?;
    assert_eq!(listed, [meta]);
    let action = |name: &str| UiEvent::Action {
        action: UiAction {
            name: name.into(),
            arg: None,
        },
    };
    let (patch, effects) = host.dispatch(action("add"), &ctx)?;
    assert!(patch.is_none());
    assert!(
        matches!(&effects[..],[HostEffect::Toast{tone:Tone::Success,..},HostEffect::RefreshPage{args,..}] if args.is_empty())
    );
    let (patch, _) = host.dispatch(action("add"), &ctx)?;
    assert_eq!(apply_frame(&first, &patch.unwrap())?, host.resync());
    let saved = host.export_state_json()?;
    assert_eq!(
        serde_json::from_str::<Json>(&saved).unwrap(),
        json!({"count":2})
    );
    let good = host.resync();
    assert!(host.dispatch(action("fail"), &ctx).is_err());
    assert_eq!(host.export_state_json()?, saved);
    assert_eq!(host.resync(), good);
    let (_, restored) = host.remount_with_state(&saved, &ctx)?;
    assert_eq!(restored.base_rev, 0);
    assert_eq!(restored.ops, good.ops);
    let mut fresh = ScreenHost::from_pack(pack, FixedClock(0), None)?;
    let (_, after) = fresh.mount_with_state(5, "counter", &saved, &ctx)?;
    assert_eq!(after.ops, good.ops);
    Ok(())
}

#[test]
fn theme_parameters_all_shapes_and_validation() -> Result<()> {
    let mut pack = PackSource::default();
    pack.insert(
        "theme.luau",
        r#"
      return theme({
        id="sky", title="Sky", params={{key="size",label="Size",default_value=0.2,min=0,max=1}},
        recipe=function(p)
          return {
            seed={hue=200,chroma=0.7},
            surfaces={{role="tile_primary",recipe={layers={
              draw.line({from={x=0,y=0},to={x=1,y=1}}),
              draw.rect({x=0,y=0,w=1,h=1}),
              draw.circle({x=0,y=0,r=p.size}),
              draw.path({points={{x=0,y=1},{x=1,y=0}}}),
              draw.dot_grid({columns=5,r=0.2}),
              draw.lines({count=2}),
              draw.gradient({stops={{at=0,color="card"},{at=1,color="primary"}}}),
              draw.text_mark({text="A",x=0,y=0,size=0.5}),
            }}}},
            atmosphere={layers={draw.particles({count=8,r=0.1,seed=1,
              anims={draw.anim({prop="alpha",source=draw.param("size"),from=0,to=1})}})}},
          }
        end,
      })
    "#,
    )?;
    for (name, body) in [
        (
            "surface",
            "surfaces={{role='card',recipe={layers={draw.dot_grid({columns=0,r=1})}}}}",
        ),
        ("overlay", "atmosphere={layers={draw.lines({count=513})}}"),
        ("typo", "shadow_sclae=1"),
        (
            "anim",
            "atmosphere={layers={draw.lines({count=1,anims={{prop='scale',from=1,to=2,source=draw.time(0)}}})}}",
        ),
    ] {
        pack.insert(
            &format!("{name}.luau"),
            format!("return theme({{id='x',title='X',recipe=function() return {{{body}}} end}})"),
        )?;
    }
    let vm = vm(pack, None)?;
    let meta = list_theme_meta(&vm, ["theme"])?;
    assert_eq!(meta[0].title, "Sky");
    let theme = build_theme(
        &vm,
        "theme",
        &[ThemeParamVal {
            key: "size".into(),
            value: 0.6,
        }],
        ThemeEnv::default(),
    )?;
    assert_eq!(theme.id, "sky");
    assert_eq!(theme.surfaces[0].recipe.layers.len(), 8);
    assert!(matches!(
        theme.surfaces[0].recipe.layers[2].op,
        DrawOp::Circle { r: 0.6, .. }
    ));
    assert!(matches!(
        build_theme(&vm, "theme", &[], ThemeEnv::default())?.surfaces[0]
            .recipe
            .layers[2]
            .op,
        DrawOp::Circle { r: 0.2, .. }
    ));
    assert!(matches!(
        theme.atmosphere.unwrap().layers[0].anims[0].source,
        AnimSource::Param { .. }
    ));
    for name in ["surface", "overlay", "typo", "anim"] {
        assert!(
            build_theme(&vm, name, &[], ThemeEnv::default()).is_err(),
            "accepted {name}"
        );
    }
    Ok(())
}

#[test]
fn store_is_atomic_bounded_and_round_trips() -> Result<()> {
    let store = Rc::new(RefCell::new(ScriptKvStore::default()));
    vm(PackSource::default(), Some(store.clone()))?.eval_source::<()>(
        r#"
        assert(store.get("missing")==nil)
        store.set("ok",{x={1,2},test=true})
        store.set("a",1)
        assert(store.keys()[1]=="a")
        store.set("a",nil)
        assert(not pcall(store.set,"ok",string.rep("x",256*1024)))
        local x=store.get("ok")
        x.test=false
        assert(store.get("ok").test and #store.keys()==1)
        local loop={}
        loop.self=loop
        assert(not pcall(store.set,"cycle",loop))
    "#,
    )?;
    let saved = store.borrow().snapshot()?;
    assert_eq!(saved, r#"{"ok":{"test":true,"x":[1,2]}}"#);
    let restored = ScriptKvStore::load(&saved)?;
    assert_eq!(restored.snapshot()?, saved);
    assert!(ScriptKvStore::load(&" ".repeat(256 * 1024 + 1)).is_err());
    Ok(())
}

#[test]
fn constructors_match_declarations() -> Result<()> {
    let declarations = include_str!("../../../scripts/engine.d.luau");
    let vm = vm(PackSource::default(), None)?;
    let mut kinds = Vec::new();
    for line in declarations.lines() {
        if let Some((kind, _)) = line.trim().split_once(": (props: ") {
            vm.eval_source::<()>(format!("assert(type(ui.{kind}) == 'function')"))?;
            kinds.push(kind);
        }
    }
    assert_eq!(kinds.len(), 40);
    let listed: u32 = vm.eval_source("local n=0 for _ in ui do n+=1 end return n")?;
    assert_eq!(listed as usize, kinds.len());
    // `Icon` lists exactly the icons the shell draws.
    let union = declarations
        .split_once("export type Icon =")
        .unwrap()
        .1
        .split("\n\n")
        .next()
        .unwrap();
    let icons: Vec<&str> = union.split('"').skip(1).step_by(2).collect();
    assert_eq!(icons, KNOWN_ICONS);
    vm.eval_source(
        r#"
        local settings={{items={
            setting.bool({key="a",title="A",default=true}),
            setting.number({key="b",title="B",default=1,min=0,max=3}),
            setting.choice({key="c",title="C",default="a",options={{id="a",label="A"}}}),
            setting.text({key="d",title="D",default=""}),
        }}}
        assert(settings[1].items[1]._kind=="bool")
        assert(settings[1].items[4].props.key=="d")
        assert(not pcall(setting.bool,{key="a",title="A",defalt=true}))
        assert(not pcall(setting.bool,{key="a",title="A",default=true,icon="life-buoy"}))
        assert(settings_layout==nil and ui.col==nil)
    "#,
    )
}

#[test]
fn exact_node_depth_and_store_limits_are_accepted() -> Result<()> {
    let frame = render(r#"return ui.row({},table.create(1499,ui.text({text="a"})))"#)?;
    assert_eq!(nodes(&frame).count(), 1500);
    let frame = render(
        r#"
        local node=ui.text({text="bottom"})
        for i=1,23 do node=ui.column({},{node}) end
        return node
    "#,
    )?;
    assert_eq!(nodes(&frame).count(), 24);
    let store = Rc::new(RefCell::new(ScriptKvStore::default()));
    vm(PackSource::default(), Some(store.clone()))?.eval_source::<()>(
        r#"
        store.set("n",table.create(20000,0))
        store.set("n",string.rep("x",256*1024-8))
        assert(not pcall(store.set,"n",string.rep("x",256*1024-7)))
    "#,
    )?;
    assert_eq!(store.borrow().snapshot()?.len(), 256 * 1024);
    Ok(())
}

#[test]
fn marks_screen_from_loading_to_expanded_demo_course() -> Result<()> {
    let mut pack = PackSource::default();
    pack.insert(
        "shared/marks.luau",
        include_str!("../../../scripts/shared/marks.luau"),
    )?;
    pack.insert(
        "screens/marks.luau",
        include_str!("../../../scripts/screens/marks.luau"),
    )?;
    let demo: Json =
        serde_json::from_str(include_str!("../../../backend/guides/demo.json")).unwrap();
    let data = demo["pages"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(key, _)| key.starts_with("marks@"))
        .unwrap()
        .1;
    let mut ctx = ScreenCtx {
        demo: true,
        insights: true,
        ..ScreenCtx::default()
    };
    let mut host = ScreenHost::from_pack(pack, FixedClock(0), None)?;
    let (_, loading) = host.mount(7, "screens/marks", &ctx)?;
    ctx.pages.insert(
        "marks".into(),
        json!({"status":"ready","data":data,"updated_at":0,"refreshing":false}),
    );
    let ready = apply_frame(&loading, &host.update_ctx(&ctx)?.unwrap())?;
    assert_eq!(ready, host.resync());
    let action = nodes(&ready)
        .find_map(|node| match &node.kind {
            UiNodeKind::SectionCard { on_press, .. } => on_press.clone(),
            _ => None,
        })
        .unwrap();
    let (patch, effects) = host.dispatch(UiEvent::Action { action }, &ctx)?;
    assert!(effects.is_empty());
    let open = apply_frame(&ready, &patch.unwrap())?;
    assert_eq!(open, host.resync());
    assert!(nodes(&open).count() > nodes(&ready).count());
    ctx.insights = false;
    assert_eq!(
        apply_frame(&open, &host.update_ctx(&ctx)?.unwrap())?,
        host.resync()
    );
    Ok(())
}

#[test]
fn a_bad_prop_fails_at_the_line_that_wrote_it() -> Result<()> {
    let mut pack = PackSource::default();
    pack.insert(
        "screens/typo.luau",
        "local function card()\n\treturn ui.text({ text = 'x', colour = 'red' })\nend\nreturn card",
    )?;
    pack.insert(
        "screens/shape.luau",
        "return function()\n\treturn draw.circle({ x = 0, y = 0, r = 1, dash = 'dotted' })\nend",
    )?;
    let vm = vm(pack, None)?;
    for (path, expected) in [
        (
            "screens/typo",
            "screens/typo.luau:2: ui.text: unknown field `colour`",
        ),
        ("screens/shape", "screens/shape.luau:2: draw.circle: "),
    ] {
        let error = vm
            .eval_source::<()>(format!("import('{path}')()"))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{error}");
    }
    let error = vm
        .eval_source::<()>("ui.icon({ icon = 'life-buoy' })")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("ui.icon: unknown icon 'life-buoy'"),
        "{error}"
    );
    Ok(())
}

#[test]
fn lowering_names_the_node_that_failed() {
    // The constructor remembers the props it has checked by name, so this one is caught only where
    // the tree is lowered, by its path.
    let error = render(
        r#"
        local good = ui.badge({label="a", tone="accent"})
        return ui.column({}, {ui.row({key="r"}, {good, ui.badge({label="b", tone="puce"})})})
    "#,
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains(r#"column[1] > row("r") > badge[2]: unknown variant `puce`"#),
        "{error}"
    );
}

#[test]
fn merged_kinds_and_page_lists_lower() -> Result<()> {
    let frame = render(
        r#"
        return ui.page({page="marks", pages={"grades","marks"}, semester=true}, {
            ui.column({label="Totals"}, {
                ui.text({text="84%", roll=true, heading=true}),
                ui.badge({label="Next", chip=true, tone="accent"}),
                ui.group_item({title="Room", value="114", copy=true, secret=true}),
                ui.native_slot({slot="faculty_sheet", arg="7", on_dismiss="close"}),
            }),
        })
    "#,
    )?;
    let kinds: Vec<&UiNodeKind> = nodes(&frame).map(|node| &node.kind).collect();
    assert!(kinds.iter().any(|kind| matches!(kind,
        UiNodeKind::Page { page: Some(page), pages, semester: true, .. }
            if page == "marks" && pages == &["marks", "grades"])));
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, UiNodeKind::Column { label: Some(l), .. } if l == "Totals"))
    );
    assert!(kinds.iter().any(|kind| matches!(
        kind,
        UiNodeKind::Text {
            roll: true,
            heading: true,
            ..
        }
    )));
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, UiNodeKind::Badge { chip: true, .. }))
    );
    assert!(kinds.iter().any(|kind| matches!(
        kind,
        UiNodeKind::GroupItem {
            copy: true,
            secret: true,
            ..
        }
    )));
    assert!(kinds.iter().any(|kind| matches!(kind,
        UiNodeKind::NativeSlot { on_dismiss: Some(action), .. } if action.name == "close")));
    // A page that names only `pages` leads with the first.
    let frame = render(r#"return ui.page({pages={"marks","grades"}}, {})"#)?;
    assert!(nodes(&frame).any(|node| matches!(&node.kind,
        UiNodeKind::Page { page: Some(page), .. } if page == "marks")));
    Ok(())
}

#[test]
fn themes_read_their_env_and_draw_in_dp() -> Result<()> {
    let mut pack = PackSource::default();
    pack.insert(
        "theme.luau",
        r#"
      return theme({
        id="env", title="Env",
        recipe=function(p, env)
          if env.pure_black then return { atmosphere = nil } end
          return {
            atmosphere={layers={
              draw.dot_grid({columns=40, r=1, pitch_dp=24, unit="dp"}),
              draw.line({from={x=16,y=-16},to={x=-16,y=-16},unit="dp",dash="dotted"}),
              draw.gradient({stops={{at=0,color="accent"},{at=1,color="accent",alpha=0}},
                radial=true, center={x=0.8,y=0.1}, radius=0.6}),
              draw.lines({count=40, pitch_dp=28, dash="dashed", anims=env.reduced_motion and {} or
                {draw.anim({prop="translate_y", source=draw.time(9000), from=0, to=28})}}),
            }},
          }
        end,
      })
    "#,
    )?;
    let vm = vm(pack, None)?;
    let lit = build_theme(&vm, "theme", &[], ThemeEnv::default())?;
    let layers = lit.atmosphere.unwrap().layers;
    assert!(matches!(
        layers[0].op,
        DrawOp::DotGrid {
            pitch_dp: Some(24.0),
            ..
        }
    ));
    assert_eq!(
        (layers[1].unit, layers[1].dash),
        (DrawUnit::Dp, DrawDash::Dotted)
    );
    assert!(matches!(
        layers[1].op,
        DrawOp::Line {
            to: DrawPoint { x: -16.0, .. },
            ..
        }
    ));
    assert!(matches!(
        layers[2].op,
        DrawOp::Gradient {
            radius: Some(0.6),
            center: Some(_),
            ..
        }
    ));
    assert_eq!(layers[3].anims.len(), 1);
    let still = ThemeEnv {
        reduced_motion: true,
        ..ThemeEnv::default()
    };
    let layers = build_theme(&vm, "theme", &[], still)?
        .atmosphere
        .unwrap()
        .layers;
    assert!(layers[3].anims.is_empty());
    let black = ThemeEnv {
        dark: true,
        pure_black: true,
        reduced_motion: false,
    };
    assert_eq!(build_theme(&vm, "theme", &[], black)?.atmosphere, None);
    Ok(())
}
