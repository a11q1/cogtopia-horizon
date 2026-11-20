//! Client drawing of the kinetic blocks: a rotor that turns on this client's
//! animation clock, drawn with a static hub.
//!
//! The three blocks have `render_shape: ENTITYBLOCK_ANIMATED`, so their
//! blockstate model is left out of the chunk mesh and this submission is the
//! whole block. Nothing here runs on a server. The hooks it answers
//! (`standalone_models`, `model_baking_completed` and `block_entity_submit`)
//! are client-side, and the state it reads is what the server already
//! replicates in `block_entity_update_tag`: `kind`, `axis`, `rpm` and
//! `direction` (the sign of `rpm`). It writes no world state.
//!
//! A frame is not rebuilt from scratch: after the rotor is submitted,
//! `BlockEntityDrawContext::keep` caches the geometry until the block entity,
//! its state, its light or the resource packs change, while
//! `BlockEntityDrawContext::spin` keeps the marked quads turning on the
//! animation clock without asking the mod again.
//!
//! Create's rotation convention is one RPM = 0.3° per tick. `spin` already
//! interpolates with the frame's partial tick (`animation_time` is in ticks
//! with the partial tick), so the angle the game draws is
//! `animation_time * rpm * 0.3 + phase`.

use std::collections::BTreeMap;
use std::sync::RwLock;

use mod_api::{
    BlockEntitySubmitEvent, ClientHost, Identifier, ModelRef, StandaloneModelForm,
    StandaloneModelsEvent, TerrainModelOptions,
};

use crate::kinetic::Axis;
use crate::{Part, PartKind};

/// Degrees a part turns through in one tick at one RPM.
const DEGREES_PER_RPM_TICK: f32 = 0.3;

/// The standalone source models. Each rotor is authored along +Y; the
/// blockstate baker's turns make the X and Z forms.
const SHAFT_ROTOR: &str = "create:block/shaft_rotor";
const COG_ROTOR: &str = "create:block/cogwheel_rotor";
const LARGE_COG_ROTOR: &str = "create:block/large_cogwheel_rotor";
/// The static bearing every rotor turns in. Drawn once per block, unturned.
const HUB: &str = "create:block/rotor_hub";

/// `<name>_rotor_<axis>` -> (source model, quarter-turns in X, Y, Z order).
///
/// The turns are the same ones the blockstates used before this renderer:
/// `axis=z` was `x: 90`, `axis=x` was `x: 90, y: 90`. Matching them keeps the
/// rotor's local +Y on the block's `axis` for every state.
const FORMS: [(&str, [u8; 3]); 3] = [("x", [1, 1, 0]), ("y", [0, 0, 0]), ("z", [1, 0, 0])];

/// The baked model of each kind, indexed by [`axis_index`], plus the shared
/// static hub. A block with `render_shape: ENTITYBLOCK_ANIMATED` has no chunk
/// mesh of its own: these draws are the whole block.
struct Rotors {
    hub: ModelRef,
    shaft: [ModelRef; 3],
    cog: [ModelRef; 3],
    large_cog: [ModelRef; 3],
}

/// Resolved in `model_baking_completed` and replaced on every successful
/// resource load. `None` until the first bake finishes, and after a load that
/// could not resolve every rotor.
static ROTORS: RwLock<Option<Rotors>> = RwLock::new(None);

/// The last submitted phase of each block, so a speed change does not snap
/// the rotor back to angle zero. Bounded: over [`MAX_PHASES`] entries the map
/// is cleared rather than grown without limit.
static PHASES: RwLock<BTreeMap<[i32; 3], Phase>> = RwLock::new(BTreeMap::new());

/// How many block positions keep a phase. A client that saw more than this
/// many kinetic blocks drops the older phases; the next speed change of a
/// dropped block starts from zero.
const MAX_PHASES: usize = 4096;

#[derive(Clone, Copy)]
struct Phase {
    /// Degrees per tick the last kept geometry was submitted with.
    speed: f32,
    /// Its `phase` argument.
    phase: f32,
}

/// Collect the standalone models once, before resources load: the static hub
/// as a plain id, and three turned forms per rotor kind. Plain names would
/// bake unturned; the turned forms are what let the renderer pick the model
/// that already lies on the block's axis.
pub(crate) fn register_models(event: &mut StandaloneModelsEvent<'_>) {
    event.models.push(HUB.to_owned());
    for (name, source) in [
        ("shaft", SHAFT_ROTOR),
        ("cogwheel", COG_ROTOR),
        ("large_cogwheel", LARGE_COG_ROTOR),
    ] {
        for (axis, turns) in FORMS {
            event.forms.push(StandaloneModelForm::Rotated {
                id: form_id(name, axis),
                model: source.to_owned(),
                turns,
                uvlock: false,
            });
        }
    }
}

/// Resolve every rotor model in the freshly baked store and publish the new
/// handles. A partial failure leaves the renderer off until the next load
/// instead of mixing handles from two generations.
pub(crate) fn resolve_models(host: &dyn ClientHost) {
    let hub = resolve_id(host, HUB);
    let shaft = resolve_kind(host, "shaft");
    let cog = resolve_kind(host, "cogwheel");
    let large_cog = resolve_kind(host, "large_cogwheel");
    let resolved = match (hub, shaft, cog, large_cog) {
        (Some(hub), Some(shaft), Some(cog), Some(large_cog)) => Some(Rotors {
            hub,
            shaft,
            cog,
            large_cog,
        }),
        _ => None,
    };
    let mut slot = match ROTORS.write() {
        Ok(slot) => slot,
        Err(poisoned) => poisoned.into_inner(),
    };
    *slot = resolved;
}

/// Draw the moving part of one driven block. `block_entity_submit` is asked
/// once a frame in view, or again only after `keep` was invalidated.
pub(crate) fn submit(event: &mut BlockEntitySubmitEvent<'_>) {
    let Ok(part) = Part::decode(&event.entity.nbt) else {
        // Empty before the chunk's tag arrives, or malformed: keep the empty
        // batch; the merge that fixes it changes the block entity and asks
        // this hook again.
        event.draw.keep();
        return;
    };
    let rotor = matches!(
        part.kind,
        PartKind::Shaft | PartKind::SmallCog | PartKind::LargeCog
    );
    if !rotor {
        // A gearbox has no single axis and the machines are not rotors: keep
        // the empty submission so the hook is not asked again every frame.
        event.draw.keep();
        return;
    }
    let Some(axis) = Axis::parse(&part.axis) else {
        event.draw.keep();
        return;
    };
    let Some((hub, model)) = models_for(part.kind, axis) else {
        // The models are not resolved yet (or a reload failed): do not keep
        // an empty batch, so the next frame tries again.
        return;
    };
    // `speed` is zero when the network is idle: the rotor is still drawn, at
    // rest, with the hub. A later start keeps the angle it stopped at.
    let speed = part.rpm as f32 * DEGREES_PER_RPM_TICK;
    let now = event.draw.animation_time();
    let phase = phase_for(event.pos, speed, now);
    // The hub is static; the rotor turns about the same block centre.
    let _ = event
        .draw
        .terrain_model(hub, TerrainModelOptions::default());
    // `spin` is in block space, whatever the pose: the model is already lying
    // on the axis, so the axis vector turns it about its own centre. A zero
    // speed freezes it at `phase`.
    event.draw.spin(axis_vector(axis), [0.5; 3], speed, phase);
    let drawn = event
        .draw
        .terrain_model(model, TerrainModelOptions::default())
        .is_ok();
    event.draw.still();
    if drawn {
        event.draw.keep();
    }
}

fn models_for(kind: PartKind, axis: Axis) -> Option<(ModelRef, ModelRef)> {
    let slot = match ROTORS.read() {
        Ok(slot) => slot,
        Err(poisoned) => poisoned.into_inner(),
    };
    let rotors = slot.as_ref()?;
    let models = match kind {
        PartKind::Shaft => &rotors.shaft,
        PartKind::SmallCog => &rotors.cog,
        PartKind::LargeCog => &rotors.large_cog,
        // `submit` refuses the other kinds before asking for a model.
        PartKind::Clutch
        | PartKind::Gearshift
        | PartKind::Gearbox
        | PartKind::Press
        | PartKind::Mixer
        | PartKind::Fan
        | PartKind::Saw => return None,
    };
    Some((rotors.hub, models[axis_index(axis)]))
}

fn axis_index(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

fn axis_vector(axis: Axis) -> [f32; 3] {
    match axis {
        Axis::X => [1.0, 0.0, 0.0],
        Axis::Y => [0.0, 1.0, 0.0],
        Axis::Z => [0.0, 0.0, 1.0],
    }
}

/// The phase that keeps a re-submitted rotor where the kept one stood:
/// `old_speed * now + old_phase == new_speed * now + new_phase`.
fn phase_for(pos: [i32; 3], speed: f32, now: f64) -> f32 {
    let mut phases = match PHASES.write() {
        Ok(phases) => phases,
        Err(poisoned) => poisoned.into_inner(),
    };
    if phases.len() >= MAX_PHASES && !phases.contains_key(&pos) {
        phases.clear();
    }
    let now = now as f32;
    let phase = phases.get(&pos).map_or(0.0, |old| {
        let angle = now * old.speed + old.phase;
        angle - now * speed
    });
    phases.insert(pos, Phase { speed, phase });
    phase
}

fn resolve_kind(host: &dyn ClientHost, name: &str) -> Option<[ModelRef; 3]> {
    let mut models = [None; 3];
    for (index, (axis, _)) in FORMS.iter().enumerate() {
        let id = form_id(name, axis);
        models[index] = Some(resolve_id(host, &id)?);
    }
    Some([models[0]?, models[1]?, models[2]?])
}

fn resolve_id(host: &dyn ClientHost, id: &str) -> Option<ModelRef> {
    let Ok(identifier) = Identifier::parse(id) else {
        eprintln!("create: invalid standalone model id {id}");
        return None;
    };
    match host.render_assets().model(&identifier) {
        Ok(model) => Some(model),
        Err(error) => {
            eprintln!("create: cannot resolve {id}: {error:?}");
            None
        }
    }
}

fn form_id(name: &str, axis: &str) -> String {
    format!("create:block/{name}_rotor_{axis}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_axis_has_one_form_and_one_model_slot() {
        assert_eq!(FORMS.len(), 3);
        assert_eq!(axis_index(Axis::X), 0);
        assert_eq!(axis_index(Axis::Y), 1);
        assert_eq!(axis_index(Axis::Z), 2);
    }

    #[test]
    fn the_forms_turn_the_y_model_onto_each_axis() {
        // The blockstate convention the old shaft/cog states used.
        assert_eq!(FORMS[0], ("x", [1, 1, 0]));
        assert_eq!(FORMS[1], ("y", [0, 0, 0]));
        assert_eq!(FORMS[2], ("z", [1, 0, 0]));
    }

    #[test]
    fn one_rpm_is_create_s_three_tenths_of_a_degree() {
        assert_eq!(16.0 * DEGREES_PER_RPM_TICK, 4.8);
        assert_eq!(axis_vector(Axis::Z), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_speed_change_keeps_the_angle_at_that_frame() {
        let pos = [1_000_000, 64, -1_000_000];
        let now = 12.5_f64;
        let slow = phase_for(pos, 4.8, now);
        let fast = phase_for(pos, 9.6, now);
        let before = now as f32 * 4.8 + slow;
        let after = now as f32 * 9.6 + fast;
        assert!((before - after).abs() < 0.001, "{before} != {after}");
    }

    #[test]
    fn stopping_freezes_the_angle_it_had() {
        let pos = [7, 8, 9];
        let now = 4.0_f64;
        let moving = phase_for(pos, 4.8, now);
        let angle = now as f32 * 4.8 + moving;
        let stopped = phase_for(pos, 0.0, now);
        assert!((stopped - angle).abs() < 0.001, "{stopped} != {angle}");
    }
}
