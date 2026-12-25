//! 2D Skeletal Rigging Data Model, Forward Kinematics (FK), 2-Bone Analytical
//! Inverse Kinematics (IK) Solver, 3 Character Skins, and Keyframed Animation Clips.
//!
//! Coordinate convention matches Spine JSON natively:
//! - `+X` right, `+Y` up, `+rotation` counter-clockwise (in centidegrees).
//! - All math is pure fixed-point integer (`Q10` pixels, `Q14` trig, centidegrees).

use alloc::{string::String, vec, vec::Vec};

use crate::math::{
    acos_q14_cdeg, atan2_cdeg, cos_q14, dist_fp, ease_in_out_q12, lerp_angle_cdeg, lerp_q12,
    normalize_cdeg, px_to_fp, rotate_scale_fp, sin_q14, Vec2Fp, CDEG_180, FP_ONE, TRIG_ONE,
    TRIG_SHIFT,
};

pub const MAX_BONES: usize = 24;
pub const CLIP_FRAMES: u8 = 16;
pub const DEFAULT_FPS: u8 = 12;

// Preloaded 12-bone Cyber-Hero rig indices
pub const BONE_ROOT: usize = 0;
pub const BONE_HIPS: usize = 1;
pub const BONE_TORSO: usize = 2;
pub const BONE_HEAD: usize = 3;
pub const BONE_ARM_L: usize = 4;
pub const BONE_FOREARM_L: usize = 5;
pub const BONE_ARM_R: usize = 6;
pub const BONE_FOREARM_R: usize = 7;
pub const BONE_THIGH_L: usize = 8;
pub const BONE_SHIN_L: usize = 9;
pub const BONE_THIGH_R: usize = 10;
pub const BONE_SHIN_R: usize = 11;

#[cfg(test)]
pub const IK_FOOT_L: usize = 0;
#[cfg(test)]
pub const IK_HAND_R: usize = 3;

/// Visual armor slot attachment style mapped to a bone and packed into the Texture Atlas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    None,
    Pelvis,
    Torso,
    Head,
    UpperArm,
    Forearm,
    Thigh,
    Shin,
    Module, // User-added child bone accessory/thruster
}

impl SlotKind {
    pub fn atlas_region(self) -> &'static str {
        match self {
            SlotKind::None => "",
            SlotKind::Pelvis => "pelvis_core",
            SlotKind::Torso => "torso_plate",
            SlotKind::Head => "visor_helm",
            SlotKind::UpperArm => "upper_arm",
            SlotKind::Forearm => "gauntlet",
            SlotKind::Thigh => "thigh_armor",
            SlotKind::Shin => "shin_boot",
            SlotKind::Module => "wing_pod",
        }
    }

    /// Packed sprite dimensions `(width, height)` in pixels for the Texture Atlas & Spine JSON.
    pub fn sprite_dims(self) -> (u32, u32) {
        match self {
            SlotKind::None => (0, 0),
            SlotKind::Pelvis => (44, 34),
            SlotKind::Torso => (72, 48),
            SlotKind::Head => (52, 46),
            SlotKind::UpperArm => (54, 24),
            SlotKind::Forearm => (52, 22),
            SlotKind::Thigh => (68, 28),
            SlotKind::Shin => (68, 28),
            SlotKind::Module => (48, 20),
        }
    }

    /// Half-thickness of the procedural armor capsule in stage pixels.
    pub fn radius_px(self) -> i32 {
        match self {
            SlotKind::None => 0,
            SlotKind::Pelvis => 13,
            SlotKind::Torso => 18,
            SlotKind::Head => 17,
            SlotKind::UpperArm => 8,
            SlotKind::Forearm => 7,
            SlotKind::Thigh => 10,
            SlotKind::Shin => 9,
            SlotKind::Module => 6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinId {
    CyberCobalt = 0,
    CrimsonMech = 1,
    EmeraldRanger = 2,
}

impl SkinId {
    pub const ALL: [SkinId; 3] = [
        SkinId::CyberCobalt,
        SkinId::CrimsonMech,
        SkinId::EmeraldRanger,
    ];

    pub fn from_index(i: usize) -> Self {
        Self::ALL[i % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            SkinId::CyberCobalt => "Cyber Cobalt",
            SkinId::CrimsonMech => "Crimson Mech",
            SkinId::EmeraldRanger => "Emerald Ranger",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            SkinId::CyberCobalt => "Cobalt",
            SkinId::CrimsonMech => "Crimson",
            SkinId::EmeraldRanger => "Emerald",
        }
    }

    pub fn atlas_prefix(self) -> &'static str {
        match self {
            SkinId::CyberCobalt => "cobalt",
            SkinId::CrimsonMech => "crimson",
            SkinId::EmeraldRanger => "emerald",
        }
    }

    pub fn palette(self) -> SkinPalette {
        match self {
            SkinId::CyberCobalt => SkinPalette {
                primary: (46, 118, 232),
                secondary: (28, 62, 134),
                dark_chassis: (24, 34, 54),
                highlight: (132, 198, 255),
                glow: (34, 238, 255),
                outline: (12, 18, 30),
            },
            SkinId::CrimsonMech => SkinPalette {
                primary: (224, 52, 68),
                secondary: (138, 28, 42),
                dark_chassis: (42, 26, 32),
                highlight: (255, 146, 136),
                glow: (255, 196, 46),
                outline: (22, 12, 16),
            },
            SkinId::EmeraldRanger => SkinPalette {
                primary: (28, 178, 114),
                secondary: (18, 102, 72),
                dark_chassis: (22, 40, 34),
                highlight: (132, 246, 188),
                glow: (176, 255, 74),
                outline: (10, 22, 18),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkinPalette {
    pub primary: (u8, u8, u8),
    pub secondary: (u8, u8, u8),
    pub dark_chassis: (u8, u8, u8),
    pub highlight: (u8, u8, u8),
    pub glow: (u8, u8, u8),
    pub outline: (u8, u8, u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveMode {
    Linear,
    EaseInOut,
    Stepped,
}

impl CurveMode {
    pub fn name(self) -> &'static str {
        match self {
            CurveMode::Linear => "Linear",
            CurveMode::EaseInOut => "EaseInOut",
            CurveMode::Stepped => "Stepped",
        }
    }
}

/// Bone definition in setup (bind) pose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoneDef {
    pub name: String,
    pub parent: Option<usize>,
    pub length_px: i32,
    pub x_fp: i32,
    pub y_fp: i32,
    pub rot_cdeg: i32,
    pub scale_pct: i32, // 50..=200 (100 = 1.0)
    pub slot_kind: SlotKind,
    pub slot_name: String,
    pub depth_order: i8, // Painter's z-order (lower draws behind)
    pub far_limb: bool,  // Slightly darker shade for far-side limb depth separation
    pub bone_color: (u8, u8, u8),
}

/// Evaluated world-space bone transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorldBone {
    pub orig: Vec2Fp,
    pub tip: Vec2Fp,
    pub world_rot_cdeg: i32,
    pub world_scale_pct: i32,
    pub local_rot_cdeg: i32,
    pub local_x_fp: i32,
    pub local_y_fp: i32,
}

/// Two-bone analytical Inverse Kinematics constraint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IkConstraint {
    pub name: String,
    pub label: String,
    pub parent_bone: usize,
    pub child_bone: usize,
    pub target: Vec2Fp,
    /// `true`: child bends CCW (`+` angle, elbows); `false`: child bends CW (`-` angle, knees).
    pub bend_positive: bool,
    pub enabled: bool,
    /// When `true`, IK target overrides animation clip pose for this chain until unpinned.
    pub pinned: bool,
}

/// Per-bone animation keyframe storing deltas relative to bind pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoneKeyframe {
    pub frame: u8,
    pub rot_delta_cdeg: i32,
    pub dx_fp: i32,
    pub dy_fp: i32,
    pub curve: CurveMode,
}

impl BoneKeyframe {
    pub const fn rot(frame: u8, deg: i32, curve: CurveMode) -> Self {
        Self {
            frame,
            rot_delta_cdeg: deg * 100,
            dx_fp: 0,
            dy_fp: 0,
            curve,
        }
    }

    pub const fn full(frame: u8, deg: i32, dx_px: i32, dy_px: i32, curve: CurveMode) -> Self {
        Self {
            frame,
            rot_delta_cdeg: deg * 100,
            dx_fp: px_to_fp(dx_px),
            dy_fp: px_to_fp(dy_px),
            curve,
        }
    }
}

/// Named animation clip with sparse per-bone keyframe tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimClip {
    pub name: String,
    pub frame_count: u8,
    pub fps: u8,
    pub tracks: Vec<Vec<BoneKeyframe>>,
}

impl AnimClip {
    pub fn ensure_bone_tracks(&mut self, bone_count: usize) {
        while self.tracks.len() < bone_count {
            self.tracks.push(Vec::new());
        }
    }

    /// Evaluate interpolated `(rot_delta_cdeg, dx_fp, dy_fp)` for `bone_idx` at `frame`.
    pub fn sample_bone(&self, bone_idx: usize, frame: u8) -> (i32, i32, i32) {
        let Some(keys) = self.tracks.get(bone_idx) else {
            return (0, 0, 0);
        };
        if keys.is_empty() {
            return (0, 0, 0);
        }
        if keys.len() == 1 || frame <= keys[0].frame {
            let k = keys[0];
            return (k.rot_delta_cdeg, k.dx_fp, k.dy_fp);
        }
        let last = *keys.last().unwrap();
        if frame >= last.frame {
            return (last.rot_delta_cdeg, last.dx_fp, last.dy_fp);
        }

        // Find enclosing keyframe span [k0, k1]
        let mut k0 = keys[0];
        let mut k1 = last;
        for w in keys.windows(2) {
            if frame >= w[0].frame && frame <= w[1].frame {
                k0 = w[0];
                k1 = w[1];
                break;
            }
        }
        if k0.frame == k1.frame || frame == k0.frame {
            return (k0.rot_delta_cdeg, k0.dx_fp, k0.dy_fp);
        }
        if frame == k1.frame {
            return (k1.rot_delta_cdeg, k1.dx_fp, k1.dy_fp);
        }

        let span = (k1.frame - k0.frame) as i32;
        let raw_t = (((frame - k0.frame) as i32) * 4096 + span / 2) / span;
        let t = match k0.curve {
            CurveMode::Linear => raw_t,
            CurveMode::EaseInOut => ease_in_out_q12(raw_t),
            CurveMode::Stepped => 0,
        };
        if t == 0 {
            return (k0.rot_delta_cdeg, k0.dx_fp, k0.dy_fp);
        }

        let rot = lerp_angle_cdeg(k0.rot_delta_cdeg, k1.rot_delta_cdeg, t);
        let dx = lerp_q12(k0.dx_fp, k1.dx_fp, t);
        let dy = lerp_q12(k0.dy_fp, k1.dy_fp, t);
        (rot, dx, dy)
    }

    pub fn has_key(&self, bone_idx: usize, frame: u8) -> Option<CurveMode> {
        self.tracks
            .get(bone_idx)?
            .iter()
            .find(|k| k.frame == frame)
            .map(|k| k.curve)
    }

    pub fn upsert_key(&mut self, bone_idx: usize, key: BoneKeyframe) {
        self.ensure_bone_tracks(bone_idx + 1);
        let track = &mut self.tracks[bone_idx];
        if let Some(existing) = track.iter_mut().find(|k| k.frame == key.frame) {
            *existing = key;
        } else {
            track.push(key);
            track.sort_by_key(|k| k.frame);
        }
    }

    pub fn remove_key(&mut self, bone_idx: usize, frame: u8) -> bool {
        let Some(track) = self.tracks.get_mut(bone_idx) else {
            return false;
        };
        if let Some(pos) = track.iter().position(|k| k.frame == frame) {
            track.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn set_curve_for_frame(&mut self, bone_idx: usize, frame: u8, curve: CurveMode) -> bool {
        let Some(track) = self.tracks.get_mut(bone_idx) else {
            return false;
        };
        // Update exact keyframe if present, otherwise update the active preceding keyframe
        if let Some(k) = track.iter_mut().find(|k| k.frame == frame) {
            k.curve = curve;
            return true;
        }
        if let Some(k) = track.iter_mut().rev().find(|k| k.frame <= frame) {
            k.curve = curve;
            return true;
        }
        if let Some(k) = track.first_mut() {
            k.curve = curve;
            return true;
        }
        false
    }
}

/// Pure fixed-point **2-Bone Analytical Inverse Kinematics Solver** using Law of Cosines.
///
/// Given:
/// - `parent_origin`: world position of parent bone pivot (`Q10`)
/// - `target`: desired world position of child bone tip (`Q10`)
/// - `len1_fp`, `len2_fp`: effective world lengths of parent & child bones (`Q10`)
/// - `grandparent_world_rot_cdeg`: world rotation of `parent`'s parent bone
/// - `bend_positive`: `true` = CCW bend (`+`, elbows), `false` = CW bend (`-`, knees)
///
/// Returns `(parent_local_rot_cdeg, child_local_rot_cdeg)`.
pub fn solve_two_bone_ik(
    parent_origin: Vec2Fp,
    target: Vec2Fp,
    len1_fp: i32,
    len2_fp: i32,
    grandparent_world_rot_cdeg: i32,
    bend_positive: bool,
) -> (i32, i32) {
    let l1 = (len1_fp.max(FP_ONE)) as i64;
    let l2 = (len2_fp.max(FP_ONE)) as i64;
    let dx = (target.x as i64) - (parent_origin.x as i64);
    let dy = (target.y as i64) - (parent_origin.y as i64);

    let alpha = atan2_cdeg(dy, dx);
    let dist_raw = dist_fp(parent_origin, target) as i64;
    let min_reach = (l1 - l2).abs() + (FP_ONE as i64 / 4);
    let max_reach = l1 + l2;
    let d = dist_raw.clamp(min_reach.max(1), max_reach);

    // Law of Cosines:
    //   cos(beta)  = (L1^2 + d^2 - L2^2) / (2 * L1 * d)
    //   cos(gamma) = (L1^2 + L2^2 - d^2) / (2 * L1 * L2)
    let l1_sq = l1 * l1;
    let l2_sq = l2 * l2;
    let d_sq = d * d;

    let cos_beta_num = (l1_sq + d_sq - l2_sq) * (TRIG_ONE as i64);
    let cos_beta_den = (2 * l1 * d).max(1);
    let cos_beta_q14 = (cos_beta_num / cos_beta_den).clamp(-(TRIG_ONE as i64), TRIG_ONE as i64) as i32;
    let beta = acos_q14_cdeg(cos_beta_q14);

    let cos_gamma_num = (l1_sq + l2_sq - d_sq) * (TRIG_ONE as i64);
    let cos_gamma_den = (2 * l1 * l2).max(1);
    let cos_gamma_q14 = (cos_gamma_num / cos_gamma_den).clamp(-(TRIG_ONE as i64), TRIG_ONE as i64) as i32;
    let gamma = acos_q14_cdeg(cos_gamma_q14);

    let (theta1_world, phi2_local) = if bend_positive {
        (normalize_cdeg(alpha - beta), normalize_cdeg(CDEG_180 - gamma))
    } else {
        (normalize_cdeg(alpha + beta), normalize_cdeg(-(CDEG_180 - gamma)))
    };
    let parent_local = normalize_cdeg(theta1_world - grandparent_world_rot_cdeg);
    (parent_local, phi2_local)
}

/// Compute forward kinematics world transforms from base bone definitions plus per-bone
/// local pose deltas `(rot_delta_cdeg, dx_fp, dy_fp)`.
pub fn solve_fk(bones: &[BoneDef], deltas: &[(i32, i32, i32)]) -> Vec<WorldBone> {
    let mut world = vec![WorldBone::default(); bones.len()];
    for (i, b) in bones.iter().enumerate() {
        let (drot, dx, dy) = deltas.get(i).copied().unwrap_or((0, 0, 0));
        let local_x = b.x_fp + dx;
        let local_y = b.y_fp + dy;
        let local_rot = normalize_cdeg(b.rot_cdeg + drot);
        let (orig, world_rot, world_scale) = if let Some(pidx) = b.parent {
            let pw = world[pidx];
            let offset = rotate_scale_fp(local_x, local_y, pw.world_rot_cdeg, pw.world_scale_pct);
            (
                Vec2Fp::new(pw.orig.x + offset.x, pw.orig.y + offset.y),
                normalize_cdeg(pw.world_rot_cdeg + local_rot),
                (pw.world_scale_pct * b.scale_pct / 100).clamp(25, 400),
            )
        } else {
            (
                Vec2Fp::new(local_x, local_y),
                local_rot,
                b.scale_pct.clamp(25, 400),
            )
        };

        let eff_len_fp = ((px_to_fp(b.length_px) as i64) * (world_scale as i64) / 100) as i32;
        let tip_dx = ((eff_len_fp as i64) * (cos_q14(world_rot) as i64)) >> TRIG_SHIFT;
        let tip_dy = ((eff_len_fp as i64) * (sin_q14(world_rot) as i64)) >> TRIG_SHIFT;
        let tip = Vec2Fp::new(orig.x + tip_dx as i32, orig.y + tip_dy as i32);

        world[i] = WorldBone {
            orig,
            tip,
            world_rot_cdeg: world_rot,
            world_scale_pct: world_scale,
            local_rot_cdeg: local_rot,
            local_x_fp: local_x,
            local_y_fp: local_y,
        };
    }
    world
}

/// Evaluate complete pose: sample clip keyframes -> merge manual overrides -> solve FK ->
/// apply active pinned 2-Bone Analytical IK constraints -> re-propagate FK cleanly.
pub fn evaluate_pose(
    bones: &[BoneDef],
    clip: &AnimClip,
    frame: u8,
    ik_constraints: &[IkConstraint],
    global_ik_enabled: bool,
) -> (Vec<WorldBone>, Vec<(i32, i32, i32)>) {
    let mut deltas: Vec<(i32, i32, i32)> = (0..bones.len())
        .map(|i| clip.sample_bone(i, frame))
        .collect();
    let mut world = solve_fk(bones, &deltas);

    if global_ik_enabled {
        let mut any_ik = false;
        for ik in ik_constraints {
            if !ik.enabled || !ik.pinned {
                continue;
            }
            if ik.parent_bone >= bones.len() || ik.child_bone >= bones.len() {
                continue;
            }
            let p_idx = ik.parent_bone;
            let c_idx = ik.child_bone;
            let gp_rot = bones[p_idx]
                .parent
                .map(|gp| world[gp].world_rot_cdeg)
                .unwrap_or(0);
            let len1_fp = ((px_to_fp(bones[p_idx].length_px) as i64)
                * (world[p_idx].world_scale_pct as i64)
                / 100) as i32;
            let len2_fp = ((px_to_fp(bones[c_idx].length_px) as i64)
                * (world[c_idx].world_scale_pct as i64)
                / 100) as i32;

            let (p_local_rot, c_local_rot) = solve_two_bone_ik(
                world[p_idx].orig,
                ik.target,
                len1_fp,
                len2_fp,
                gp_rot,
                ik.bend_positive,
            );
            deltas[p_idx].0 = normalize_cdeg(p_local_rot - bones[p_idx].rot_cdeg);
            deltas[c_idx].0 = normalize_cdeg(c_local_rot - bones[c_idx].rot_cdeg);
            any_ik = true;
        }
        if any_ik {
            world = solve_fk(bones, &deltas);
        }
    }

    (world, deltas)
}

/// Depth-sorted bone indices for clean painter's-algorithm rendering.
pub fn sorted_draw_order(bones: &[BoneDef]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..bones.len()).collect();
    order.sort_by_key(|&i| (bones[i].depth_order, i));
    order
}

/// Depth indentation level of a bone in the hierarchy tree (`root` = 0).
pub fn bone_depth(bones: &[BoneDef], mut idx: usize) -> usize {
    let mut d = 0usize;
    while let Some(p) = bones.get(idx).and_then(|b| b.parent) {
        d += 1;
        idx = p;
        if d > MAX_BONES {
            break;
        }
    }
    d
}

/// Build the preloaded articulated Cyber-Hero rig (`root` -> `hips` -> `torso` -> `head`,
/// `arm_l`/`forearm_l`, `arm_r`/`forearm_r`, `thigh_l`/`shin_l`, `thigh_r`/`shin_r`),
/// 4 two-bone IK constraints, and 3 built-in 16-frame animation clips (`Walk`, `Idle`, `Jump`).
pub fn build_cyber_hero_rig() -> (Vec<BoneDef>, Vec<IkConstraint>, Vec<AnimClip>) {
    let bone = |name: &str,
                parent: Option<usize>,
                length_px: i32,
                x_px: i32,
                y_px: i32,
                rot_deg: i32,
                slot_kind: SlotKind,
                slot_name: &str,
                depth_order: i8,
                far_limb: bool,
                bone_color: (u8, u8, u8)| BoneDef {
        name: String::from(name),
        parent,
        length_px,
        x_fp: px_to_fp(x_px),
        y_fp: px_to_fp(y_px),
        rot_cdeg: rot_deg * 100,
        scale_pct: 100,
        slot_kind,
        slot_name: String::from(slot_name),
        depth_order,
        far_limb,
        bone_color,
    };

    let bones = vec![
        bone("root", None, 0, 0, 0, 0, SlotKind::None, "", 0, false, (148, 163, 184)),
        bone("hips", Some(BONE_ROOT), 22, 0, 112, 90, SlotKind::Pelvis, "pelvis_slot", 4, false, (56, 189, 248)),
        bone("torso", Some(BONE_HIPS), 52, 22, 0, 0, SlotKind::Torso, "torso_slot", 5, false, (56, 189, 248)),
        bone("head", Some(BONE_TORSO), 34, 52, 0, 0, SlotKind::Head, "head_slot", 8, false, (34, 211, 238)),
        // Far (left) arm — draws behind torso
        bone("arm_l", Some(BONE_TORSO), 42, 46, -11, -168, SlotKind::UpperArm, "arm_l_slot", 1, true, (129, 140, 248)),
        bone("forearm_l", Some(BONE_ARM_L), 38, 42, 0, 24, SlotKind::Forearm, "forearm_l_slot", 2, true, (165, 180, 252)),
        // Near (right) arm — draws in front of torso
        bone("arm_r", Some(BONE_TORSO), 42, 46, 11, 168, SlotKind::UpperArm, "arm_r_slot", 9, false, (96, 165, 250)),
        bone("forearm_r", Some(BONE_ARM_R), 38, 42, 0, 24, SlotKind::Forearm, "forearm_r_slot", 10, false, (147, 197, 253)),
        // Far (left) leg — draws behind hips
        bone("thigh_l", Some(BONE_HIPS), 56, 0, -7, -176, SlotKind::Thigh, "thigh_l_slot", 2, true, (52, 211, 153)),
        bone("shin_l", Some(BONE_THIGH_L), 54, 56, 0, -10, SlotKind::Shin, "shin_l_slot", 3, true, (110, 231, 183)),
        // Near (right) leg — draws in front of hips
        bone("thigh_r", Some(BONE_HIPS), 56, 0, 7, 176, SlotKind::Thigh, "thigh_r_slot", 6, false, (251, 191, 36)),
        bone("shin_r", Some(BONE_THIGH_R), 54, 56, 0, -10, SlotKind::Shin, "shin_r_slot", 7, false, (253, 224, 71)),
    ];

    let clips = vec![
        build_walk_clip(bones.len()),
        build_idle_clip(bones.len()),
        build_jump_clip(bones.len()),
    ];

    // Initialize 4 two-bone IK constraints synced to Frame 4 (index 3) of Walk
    let (pose, _) = evaluate_pose(&bones, &clips[0], 3, &[], false);
    let ik_constraints = vec![
        IkConstraint {
            name: String::from("ik_foot_l"),
            label: String::from("Foot L"),
            parent_bone: BONE_THIGH_L,
            child_bone: BONE_SHIN_L,
            target: pose[BONE_SHIN_L].tip,
            bend_positive: false, // Knee bends forward (+X) -> CW shin angle
            enabled: true,
            pinned: false,
        },
        IkConstraint {
            name: String::from("ik_foot_r"),
            label: String::from("Foot R"),
            parent_bone: BONE_THIGH_R,
            child_bone: BONE_SHIN_R,
            target: pose[BONE_SHIN_R].tip,
            bend_positive: false,
            enabled: true,
            pinned: false,
        },
        IkConstraint {
            name: String::from("ik_hand_l"),
            label: String::from("Hand L"),
            parent_bone: BONE_ARM_L,
            child_bone: BONE_FOREARM_L,
            target: pose[BONE_FOREARM_L].tip,
            bend_positive: true, // Elbow bends backward (-X) -> CCW forearm angle
            enabled: true,
            pinned: false,
        },
        IkConstraint {
            name: String::from("ik_hand_r"),
            label: String::from("Hand R"),
            parent_bone: BONE_ARM_R,
            child_bone: BONE_FOREARM_R,
            target: pose[BONE_FOREARM_R].tip,
            bend_positive: true,
            enabled: true,
            pinned: false,
        },
    ];

    (bones, ik_constraints, clips)
}

fn build_walk_clip(bone_count: usize) -> AnimClip {
    let mut clip = AnimClip {
        name: String::from("Walk"),
        frame_count: CLIP_FRAMES,
        fps: DEFAULT_FPS,
        tracks: vec![Vec::new(); bone_count],
    };

    // Hips vertical stride bounce + athletic forward lean
    // F0: Left Passing (high) -> F3 (Frame 4 startup!): Peak Right Stride -> F8: Right Passing (high) -> F12: Peak Left Stride
    clip.tracks[BONE_HIPS] = vec![
        BoneKeyframe::full(0, -5, 0, 7, CurveMode::EaseInOut),
        BoneKeyframe::full(3, -8, 2, -5, CurveMode::EaseInOut),
        BoneKeyframe::full(8, -5, 0, 7, CurveMode::EaseInOut),
        BoneKeyframe::full(12, -8, 2, -5, CurveMode::EaseInOut),
        BoneKeyframe::full(15, -5, 0, 5, CurveMode::Linear),
    ];
    // Torso counter-sway
    clip.tracks[BONE_TORSO] = vec![
        BoneKeyframe::rot(0, -4, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -7, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, -4, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -7, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -4, CurveMode::Linear),
    ];
    // Head stabilization (keeps glowing visor level scanning forward)
    clip.tracks[BONE_HEAD] = vec![
        BoneKeyframe::rot(0, 8, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 13, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 8, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 13, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 8, CurveMode::Linear),
    ];
    // Right leg (near): planted at F0 -> Peak forward stride at F3 (Frame 4!) -> lifted passing at F8 -> trailing back at F12
    clip.tracks[BONE_THIGH_R] = vec![
        BoneKeyframe::rot(0, 4, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 40, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 30, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -32, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -2, CurveMode::Linear),
    ];
    clip.tracks[BONE_SHIN_R] = vec![
        BoneKeyframe::rot(0, -8, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -8, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, -58, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -30, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -12, CurveMode::Linear),
    ];
    // Left leg (far): lifted passing at F0 -> trailing push-off at F3 (Frame 4!) -> planted at F8 -> Peak forward stride at F12
    clip.tracks[BONE_THIGH_L] = vec![
        BoneKeyframe::rot(0, 30, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -32, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 4, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 40, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 28, CurveMode::Linear),
    ];
    clip.tracks[BONE_SHIN_L] = vec![
        BoneKeyframe::rot(0, -58, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -32, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, -8, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -8, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -48, CurveMode::Linear),
    ];
    // Near (right) arm swings opposite to right leg
    clip.tracks[BONE_ARM_R] = vec![
        BoneKeyframe::rot(0, 14, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -34, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, -14, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 38, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 18, CurveMode::Linear),
    ];
    clip.tracks[BONE_FOREARM_R] = vec![
        BoneKeyframe::rot(0, 32, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 18, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 16, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 40, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 34, CurveMode::Linear),
    ];
    // Far (left) arm swings opposite to left leg
    clip.tracks[BONE_ARM_L] = vec![
        BoneKeyframe::rot(0, -14, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 40, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 16, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -34, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -18, CurveMode::Linear),
    ];
    clip.tracks[BONE_FOREARM_L] = vec![
        BoneKeyframe::rot(0, 16, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 42, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 32, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 18, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 16, CurveMode::Linear),
    ];

    clip
}

fn build_idle_clip(bone_count: usize) -> AnimClip {
    let mut clip = AnimClip {
        name: String::from("Idle"),
        frame_count: CLIP_FRAMES,
        fps: DEFAULT_FPS,
        tracks: vec![Vec::new(); bone_count],
    };

    clip.tracks[BONE_HIPS] = vec![
        BoneKeyframe::full(0, 0, 0, -2, CurveMode::EaseInOut),
        BoneKeyframe::full(7, -2, 0, 4, CurveMode::EaseInOut),
        BoneKeyframe::full(15, 0, 0, -2, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_TORSO] = vec![
        BoneKeyframe::rot(0, 0, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, 4, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 0, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_HEAD] = vec![
        BoneKeyframe::rot(0, -2, CurveMode::EaseInOut),
        BoneKeyframe::rot(5, 4, CurveMode::EaseInOut),
        BoneKeyframe::rot(11, -5, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -2, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_ARM_R] = vec![
        BoneKeyframe::rot(0, -8, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, -2, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -8, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_FOREARM_R] = vec![
        BoneKeyframe::rot(0, 22, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, 32, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 22, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_ARM_L] = vec![
        BoneKeyframe::rot(0, 12, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, 18, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 12, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_FOREARM_L] = vec![
        BoneKeyframe::rot(0, 26, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, 36, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 26, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_THIGH_L] = vec![
        BoneKeyframe::rot(0, 12, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, 8, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 12, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_SHIN_L] = vec![
        BoneKeyframe::rot(0, -14, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, -8, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -14, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_THIGH_R] = vec![
        BoneKeyframe::rot(0, -10, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, -6, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -10, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_SHIN_R] = vec![
        BoneKeyframe::rot(0, -10, CurveMode::EaseInOut),
        BoneKeyframe::rot(7, -6, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -10, CurveMode::EaseInOut),
    ];

    clip
}

fn build_jump_clip(bone_count: usize) -> AnimClip {
    let mut clip = AnimClip {
        name: String::from("Jump"),
        frame_count: CLIP_FRAMES,
        fps: DEFAULT_FPS,
        tracks: vec![Vec::new(); bone_count],
    };

    // Anticipation crouch (F3) -> Launch (F5) -> High Apex Tuck (F8) -> Landing Squash (F12) -> Recover (F15)
    clip.tracks[BONE_HIPS] = vec![
        BoneKeyframe::full(0, 0, 0, 0, CurveMode::EaseInOut),
        BoneKeyframe::full(3, -12, -4, -22, CurveMode::EaseInOut),
        BoneKeyframe::full(8, -6, 6, 48, CurveMode::EaseInOut),
        BoneKeyframe::full(12, -10, 2, -16, CurveMode::EaseInOut),
        BoneKeyframe::full(15, 0, 0, 0, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_TORSO] = vec![
        BoneKeyframe::rot(0, 0, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -14, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 10, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -12, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 0, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_HEAD] = vec![
        BoneKeyframe::rot(0, 0, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 18, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, -8, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 14, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 0, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_THIGH_R] = vec![
        BoneKeyframe::rot(0, 6, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 44, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 56, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 36, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 6, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_SHIN_R] = vec![
        BoneKeyframe::rot(0, -10, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -68, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, -82, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -56, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -10, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_THIGH_L] = vec![
        BoneKeyframe::rot(0, -6, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 38, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 22, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 28, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -6, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_SHIN_L] = vec![
        BoneKeyframe::rot(0, -10, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -64, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, -58, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -52, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, -10, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_ARM_R] = vec![
        BoneKeyframe::rot(0, 0, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -46, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 128, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -32, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 0, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_FOREARM_R] = vec![
        BoneKeyframe::rot(0, 14, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 24, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 28, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 20, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 14, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_ARM_L] = vec![
        BoneKeyframe::rot(0, 0, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, -38, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 114, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, -24, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 0, CurveMode::EaseInOut),
    ];
    clip.tracks[BONE_FOREARM_L] = vec![
        BoneKeyframe::rot(0, 14, CurveMode::EaseInOut),
        BoneKeyframe::rot(3, 22, CurveMode::EaseInOut),
        BoneKeyframe::rot(8, 34, CurveMode::EaseInOut),
        BoneKeyframe::rot(12, 18, CurveMode::EaseInOut),
        BoneKeyframe::rot(15, 14, CurveMode::EaseInOut),
    ];

    clip
}
