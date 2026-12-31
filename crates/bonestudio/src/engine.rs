//! BoneStudio Pro — Document Engine, 16-Level Undo/Redo, Live 2-Bone IK Dragging,
//! FK Bone Posing, Keyframe Dopesheet Editing, Skin Switching, and Filesystem I/O.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use studio_io::FsBackend;

use crate::export::{
    apply_spine_skel_json, export_animated_gif, export_spine_skel_json, export_spritesheet_png,
    export_texture_atlas,
};
use crate::math::{
    atan2_cdeg, dist_fp, fp_round_px, normalize_cdeg, px_to_fp, Vec2Fp,
};
use crate::rig::{
    build_cyber_hero_rig, evaluate_pose, AnimClip, BoneDef, BoneKeyframe, CurveMode, IkConstraint,
    SkinId, SlotKind, WorldBone, BONE_THIGH_L, MAX_BONES,
};

pub const MAX_UNDO: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageDrag {
    IkHandle {
        ik_idx: usize,
        snapshot_taken: bool,
    },
    RotateBone {
        bone_idx: usize,
        start_angle_cdeg: i32,
        orig_rot_cdeg: i32,
        snapshot_taken: bool,
    },
}

#[derive(Debug, Clone)]
struct UndoSnapshot {
    bones: Vec<BoneDef>,
    ik_constraints: Vec<IkConstraint>,
    clips: Vec<AnimClip>,
    selected_bone: usize,
    selected_ik: usize,
    current_clip: usize,
    current_frame: u8,
    skin: SkinId,
}

pub struct BoneStudioEngine {
    pub bones: Vec<BoneDef>,
    pub ik_constraints: Vec<IkConstraint>,
    pub clips: Vec<AnimClip>,
    pub world_pose: Vec<WorldBone>,
    pub pose_deltas: Vec<(i32, i32, i32)>,

    pub current_clip: usize,
    pub current_frame: u8,
    pub playing: bool,
    pub loop_playback: bool,

    pub selected_bone: usize,
    pub selected_ik: usize,
    pub bone_scroll: usize,
    pub skin: SkinId,
    pub ik_enabled: bool,
    pub show_bones: bool,
    pub show_mesh: bool,
    pub curve_mode: CurveMode,

    pub file_path: String,
    pub focus: FocusField,
    pub drag: Option<StageDrag>,
    pub status: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl BoneStudioEngine {
    pub fn new() -> Self {
        let (bones, ik_constraints, clips) = build_cyber_hero_rig();
        let mut sem_log = SemanticLogger::new("bonestudio");
        sem_log.record(
            0,
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "bonestudio",
            "Cyber-Hero rig Walk F4/16",
        );
        let mut eng = Self {
            bones,
            ik_constraints,
            clips,
            world_pose: Vec::new(),
            pose_deltas: Vec::new(),
            current_clip: 0,    // Walk
            current_frame: 3,   // Mid-stride Frame 4/16 (0-indexed 3)
            playing: false,     // Opens paused on Frame 4 of Walk (< 5ms response)
            loop_playback: true,
            selected_bone: BONE_THIGH_L,
            selected_ik: 0,     // Foot L
            bone_scroll: 0,
            skin: SkinId::CyberCobalt,
            ik_enabled: true,
            show_bones: true,
            show_mesh: true,
            curve_mode: CurveMode::EaseInOut,
            file_path: String::from("/home/rig.skel.json"),
            focus: FocusField::None,
            drag: None,
            status: String::from("Walk F4/16 paused (12 FPS) — Space: Play, Drag IK handle or bone"),
            dirty: false,
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        eng.recompute_pose(true);
        eng
    }

    pub fn active_clip(&self) -> &AnimClip {
        &self.clips[self.current_clip]
    }

    #[cfg(test)]
    pub fn active_clip_mut(&mut self) -> &mut AnimClip {
        &mut self.clips[self.current_clip]
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn capture_snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            bones: self.bones.clone(),
            ik_constraints: self.ik_constraints.clone(),
            clips: self.clips.clone(),
            selected_bone: self.selected_bone,
            selected_ik: self.selected_ik,
            current_clip: self.current_clip,
            current_frame: self.current_frame,
            skin: self.skin,
        }
    }

    fn push_undo(&mut self) {
        let snap = self.capture_snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        self.dirty = true;
    }

    fn restore_snapshot(&mut self, snap: UndoSnapshot) {
        self.bones = snap.bones;
        self.ik_constraints = snap.ik_constraints;
        self.clips = snap.clips;
        self.selected_bone = snap.selected_bone.min(self.bones.len().saturating_sub(1));
        self.selected_ik = snap.selected_ik.min(self.ik_constraints.len().saturating_sub(1));
        self.current_clip = snap.current_clip.min(self.clips.len().saturating_sub(1));
        self.current_frame = snap.current_frame.min(self.active_clip().frame_count.saturating_sub(1));
        self.skin = snap.skin;
        self.recompute_pose(false);
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let cur = self.capture_snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore_snapshot(prev);
        self.status = format!("Undo ({} remaining)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = self.capture_snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore_snapshot(next);
        self.status = format!("Redo ({} remaining)", self.redo_stack.len());
        true
    }

    /// Re-evaluate FK + active pinned 2-Bone Analytical IK.
    /// If `sync_unpinned_ik` is true, unpinned IK handle coordinates follow animated limb tips.
    pub fn recompute_pose(&mut self, sync_unpinned_ik: bool) {
        let clip = &self.clips[self.current_clip];
        let (world, deltas) = evaluate_pose(
            &self.bones,
            clip,
            self.current_frame,
            &self.ik_constraints,
            self.ik_enabled,
        );
        self.world_pose = world;
        self.pose_deltas = deltas;

        if sync_unpinned_ik {
            for ik in &mut self.ik_constraints {
                if !ik.pinned && ik.child_bone < self.world_pose.len() {
                    ik.target = self.world_pose[ik.child_bone].tip;
                }
            }
        }
    }

    pub fn unpin_all_ik(&mut self) {
        for ik in &mut self.ik_constraints {
            ik.pinned = false;
        }
    }

    pub fn reset_rig(&mut self) {
        self.push_undo();
        let (bones, ik_constraints, clips) = build_cyber_hero_rig();
        self.bones = bones;
        self.ik_constraints = ik_constraints;
        self.clips = clips;
        self.current_clip = 0;
        self.current_frame = 3;
        self.playing = false;
        self.selected_bone = BONE_THIGH_L;
        self.selected_ik = 0;
        self.bone_scroll = 0;
        self.ik_enabled = true;
        self.show_bones = true;
        self.show_mesh = true;
        self.recompute_pose(true);
        self.status = String::from("Reset Cyber-Hero rig to Walk F4/16");
    }

    // ========================================================================
    // Clip & Frame Timeline Controls
    // ========================================================================

    pub fn select_clip(&mut self, idx: usize) {
        if idx >= self.clips.len() {
            return;
        }
        self.current_clip = idx;
        self.current_frame = if idx == 0 { 3 } else { 0 };
        self.unpin_all_ik();
        self.recompute_pose(true);
        self.status = format!(
            "Clip: {} ({} frames @ {} FPS)",
            self.active_clip().name,
            self.active_clip().frame_count,
            self.active_clip().fps
        );
    }

    pub fn select_frame(&mut self, frame: u8) {
        let max_f = self.active_clip().frame_count.saturating_sub(1);
        self.current_frame = frame.min(max_f);
        self.unpin_all_ik();
        self.recompute_pose(true);
        if let Some(curve) = self.active_clip().has_key(self.selected_bone, self.current_frame) {
            self.curve_mode = curve;
        }
    }

    pub fn prev_frame(&mut self) {
        let count = self.active_clip().frame_count.max(1);
        let next = if self.current_frame == 0 {
            count - 1
        } else {
            self.current_frame - 1
        };
        self.select_frame(next);
    }

    pub fn next_frame(&mut self) {
        let count = self.active_clip().frame_count.max(1);
        let next = (self.current_frame + 1) % count;
        self.select_frame(next);
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        if self.playing {
            self.unpin_all_ik();
            self.status = format!(
                "Playing {} @ {} FPS",
                self.active_clip().name,
                self.active_clip().fps
            );
        } else {
            self.status = format!(
                "Paused {} at F{}/{}",
                self.active_clip().name,
                self.current_frame + 1,
                self.active_clip().frame_count
            );
        }
    }

    pub fn step_playback(&mut self) -> bool {
        if !self.playing {
            return false;
        }
        let count = self.active_clip().frame_count.max(1);
        if self.current_frame + 1 < count {
            self.current_frame += 1;
            self.unpin_all_ik();
            self.recompute_pose(true);
            true
        } else if self.loop_playback {
            self.current_frame = 0;
            self.unpin_all_ik();
            self.recompute_pose(true);
            true
        } else {
            self.playing = false;
            self.status = String::from("Playback finished");
            true
        }
    }

    pub fn toggle_loop(&mut self) {
        self.loop_playback = !self.loop_playback;
        self.status = format!("Loop: {}", if self.loop_playback { "ON" } else { "OFF" });
    }

    // ========================================================================
    // Keyframe Dopesheet Editing
    // ========================================================================

    /// Insert or update a keyframe (`K`) at `current_frame` for the selected bone
    /// (and if any IK chain is currently pinned, bakes its solved parent & child angles too).
    pub fn insert_keyframe(&mut self) {
        self.push_undo();
        let frame = self.current_frame;
        let curve = self.curve_mode;
        let mut baked_count = 0usize;

        // Bake any pinned IK chains into their bone keyframes so solved IK persists across frames
        for i in 0..self.ik_constraints.len() {
            if self.ik_constraints[i].pinned {
                let p = self.ik_constraints[i].parent_bone;
                let c = self.ik_constraints[i].child_bone;
                for bidx in [p, c] {
                    if bidx < self.pose_deltas.len() {
                        let (dr, dx, dy) = self.pose_deltas[bidx];
                        self.clips[self.current_clip].upsert_key(
                            bidx,
                            BoneKeyframe {
                                frame,
                                rot_delta_cdeg: dr,
                                dx_fp: dx,
                                dy_fp: dy,
                                curve,
                            },
                        );
                        baked_count += 1;
                    }
                }
                self.ik_constraints[i].pinned = false;
            }
        }

        // Always key the selected bone
        let sb = self.selected_bone;
        if sb < self.pose_deltas.len() {
            let (dr, dx, dy) = self.pose_deltas[sb];
            self.clips[self.current_clip].upsert_key(
                sb,
                BoneKeyframe {
                    frame,
                    rot_delta_cdeg: dr,
                    dx_fp: dx,
                    dy_fp: dy,
                    curve,
                },
            );
            baked_count = baked_count.max(1);
        }

        self.recompute_pose(true);
        self.status = format!(
            "Keyed '{}' at F{} ({}, {} track{})",
            self.bones[self.selected_bone].name,
            frame + 1,
            curve.name(),
            baked_count,
            if baked_count == 1 { "" } else { "s" }
        );
    }

    pub fn delete_keyframe(&mut self) -> bool {
        let sb = self.selected_bone;
        let f = self.current_frame;
        if self.active_clip().has_key(sb, f).is_none() {
            self.status = format!("No keyframe on '{}' at F{}", self.bones[sb].name, f + 1);
            return false;
        }
        self.push_undo();
        self.clips[self.current_clip].remove_key(sb, f);
        self.recompute_pose(true);
        self.status = format!("Deleted keyframe on '{}' at F{}", self.bones[sb].name, f + 1);
        true
    }

    pub fn set_curve_mode(&mut self, mode: CurveMode) {
        self.curve_mode = mode;
        let sb = self.selected_bone;
        let f = self.current_frame;
        self.push_undo();
        self.clips[self.current_clip].set_curve_for_frame(sb, f, mode);
        self.recompute_pose(false);
        self.status = format!(
            "Curve '{}' -> {} at F{}",
            self.bones[sb].name,
            mode.name(),
            f + 1
        );
    }

    // ========================================================================
    // Bone Hierarchy, Transform Inspector, Skin, & Display Toggles
    // ========================================================================

    pub fn select_bone(&mut self, idx: usize) {
        if idx < self.bones.len() {
            self.selected_bone = idx;
            if let Some(curve) = self.active_clip().has_key(idx, self.current_frame) {
                self.curve_mode = curve;
            }
            self.status = format!("Selected bone: {}", self.bones[idx].name);
        }
    }

    pub fn scroll_bones(&mut self, delta: i32, visible_rows: usize) {
        let max_scroll = self.bones.len().saturating_sub(visible_rows);
        if delta < 0 {
            self.bone_scroll = self.bone_scroll.saturating_sub((-delta) as usize);
        } else {
            self.bone_scroll = (self.bone_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn adjust_bone_rotation(&mut self, delta_cdeg: i32) {
        self.push_undo();
        let sb = self.selected_bone;
        self.bones[sb].rot_cdeg = normalize_cdeg(self.bones[sb].rot_cdeg + delta_cdeg);
        self.recompute_pose(true);
        self.status = format!(
            "{} rot -> {} deg",
            self.bones[sb].name,
            self.bones[sb].rot_cdeg / 100
        );
    }

    pub fn adjust_bone_length(&mut self, delta_px: i32) {
        self.push_undo();
        let sb = self.selected_bone;
        self.bones[sb].length_px = (self.bones[sb].length_px + delta_px).clamp(0, 140);
        self.recompute_pose(true);
        self.status = format!("{} length -> {}px", self.bones[sb].name, self.bones[sb].length_px);
    }

    pub fn adjust_bone_offset(&mut self, dx_px: i32, dy_px: i32) {
        self.push_undo();
        let sb = self.selected_bone;
        self.bones[sb].x_fp = (self.bones[sb].x_fp + px_to_fp(dx_px)).clamp(px_to_fp(-160), px_to_fp(160));
        self.bones[sb].y_fp = (self.bones[sb].y_fp + px_to_fp(dy_px)).clamp(px_to_fp(-160), px_to_fp(200));
        self.recompute_pose(true);
        self.status = format!(
            "{} offset -> ({}, {})",
            self.bones[sb].name,
            fp_round_px(self.bones[sb].x_fp),
            fp_round_px(self.bones[sb].y_fp)
        );
    }

    pub fn adjust_bone_scale(&mut self, delta_pct: i32) {
        self.push_undo();
        let sb = self.selected_bone;
        self.bones[sb].scale_pct = (self.bones[sb].scale_pct + delta_pct).clamp(50, 200);
        self.recompute_pose(true);
        self.status = format!("{} scale -> {}%", self.bones[sb].name, self.bones[sb].scale_pct);
    }

    pub fn set_bone_rotation_deg(&mut self, deg: i32) {
        self.push_undo();
        let sb = self.selected_bone;
        self.bones[sb].rot_cdeg = normalize_cdeg(deg.clamp(-180, 180) * 100);
        self.recompute_pose(true);
        self.status = format!(
            "{} rot -> {} deg",
            self.bones[sb].name,
            self.bones[sb].rot_cdeg / 100
        );
    }

    pub fn set_bone_length_px(&mut self, len_px: i32) {
        self.push_undo();
        let sb = self.selected_bone;
        self.bones[sb].length_px = len_px.clamp(0, 140);
        self.recompute_pose(true);
        self.status = format!("{} length -> {}px", self.bones[sb].name, self.bones[sb].length_px);
    }

    pub fn set_bone_offset_px(&mut self, x_px: Option<i32>, y_px: Option<i32>) {
        self.push_undo();
        let sb = self.selected_bone;
        if let Some(x) = x_px {
            self.bones[sb].x_fp = px_to_fp(x.clamp(-160, 160));
        }
        if let Some(y) = y_px {
            self.bones[sb].y_fp = px_to_fp(y.clamp(-160, 200));
        }
        self.recompute_pose(true);
        self.status = format!(
            "{} offset -> ({}, {})",
            self.bones[sb].name,
            fp_round_px(self.bones[sb].x_fp),
            fp_round_px(self.bones[sb].y_fp)
        );
    }

    pub fn set_bone_scale_pct(&mut self, pct: i32) {
        self.push_undo();
        let sb = self.selected_bone;
        self.bones[sb].scale_pct = pct.clamp(50, 200);
        self.recompute_pose(true);
        self.status = format!("{} scale -> {}%", self.bones[sb].name, self.bones[sb].scale_pct);
    }

    pub fn add_child_bone(&mut self) -> Option<usize> {
        if self.bones.len() >= MAX_BONES {
            self.status = format!("Max bone limit ({MAX_BONES}) reached");
            return None;
        }
        self.push_undo();
        let parent_idx = self.selected_bone;
        let parent_len = self.bones[parent_idx].length_px;
        let new_num = self.bones.len() + 1;
        let name = format!("child_{new_num}");
        let slot_name = format!("child_{new_num}_slot");
        let child = BoneDef {
            name: name.clone(),
            parent: Some(parent_idx),
            length_px: 28,
            x_fp: px_to_fp(parent_len),
            y_fp: 0,
            rot_cdeg: 2500, // +25 deg
            scale_pct: 100,
            slot_kind: SlotKind::Module,
            slot_name,
            depth_order: 11,
            far_limb: false,
            bone_color: (244, 114, 182),
        };
        self.bones.push(child);
        let new_idx = self.bones.len() - 1;
        for clip in &mut self.clips {
            clip.ensure_bone_tracks(self.bones.len());
        }
        self.selected_bone = new_idx;
        if self.bones.len() > 12 {
            self.bone_scroll = self.bones.len() - 12;
        }
        self.recompute_pose(true);
        self.status = format!(
            "Added child bone '{}' under '{}'",
            name, self.bones[parent_idx].name
        );
        Some(new_idx)
    }

    pub fn set_skin(&mut self, skin: SkinId) {
        if self.skin == skin {
            return;
        }
        self.push_undo();
        self.skin = skin;
        self.status = format!("Applied '{}' skin", skin.name());
    }

    pub fn toggle_ik_enabled(&mut self) {
        self.ik_enabled = !self.ik_enabled;
        self.recompute_pose(false);
        self.status = format!(
            "2-Bone IK Constraints: {}",
            if self.ik_enabled { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_show_bones(&mut self) {
        self.show_bones = !self.show_bones;
        self.status = format!(
            "Bone Overlay: {}",
            if self.show_bones { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_show_mesh(&mut self) {
        self.show_mesh = !self.show_mesh;
        self.status = format!(
            "Mesh Attachments: {}",
            if self.show_mesh { "ON" } else { "OFF" }
        );
    }

    // ========================================================================
    // 2-Bone Analytical IK Handle Interaction
    // ========================================================================

    pub fn select_ik(&mut self, idx: usize) {
        if idx < self.ik_constraints.len() {
            self.selected_ik = idx;
            self.selected_bone = self.ik_constraints[idx].child_bone;
            self.status = format!("Selected IK Handle: {}", self.ik_constraints[idx].label);
        }
    }

    /// Move an IK target handle in world space (`Q10`) and solve its 2-bone chain analytically.
    pub fn set_ik_target(&mut self, ik_idx: usize, target: Vec2Fp, record_undo: bool) {
        if ik_idx >= self.ik_constraints.len() {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        self.ik_enabled = true;
        self.selected_ik = ik_idx;
        let clamped = Vec2Fp::new(
            target.x.clamp(px_to_fp(-190), px_to_fp(190)),
            target.y.clamp(px_to_fp(-20), px_to_fp(270)),
        );
        self.ik_constraints[ik_idx].target = clamped;
        self.ik_constraints[ik_idx].enabled = true;
        self.ik_constraints[ik_idx].pinned = true;
        self.recompute_pose(false);
        let ik = &self.ik_constraints[ik_idx];
        let p_ang = self.world_pose[ik.parent_bone].local_rot_cdeg / 100;
        let c_ang = self.world_pose[ik.child_bone].local_rot_cdeg / 100;
        self.status = format!(
            "IK {} -> ({},{}) solved P:{}° C:{}°",
            ik.label,
            fp_round_px(clamped.x),
            fp_round_px(clamped.y),
            p_ang,
            c_ang
        );
    }

    pub fn step_selected_ik(&mut self, dx_px: i32, dy_px: i32) {
        let idx = self.selected_ik;
        if idx >= self.ik_constraints.len() {
            return;
        }
        let cur = self.ik_constraints[idx].target;
        let next = Vec2Fp::new(cur.x + px_to_fp(dx_px), cur.y + px_to_fp(dy_px));
        self.set_ik_target(idx, next, true);
    }

    // ========================================================================
    // Direct Stage Pointer Dragging (IK Handle or FK Bone Rotation)
    // ========================================================================

    pub fn begin_stage_press(&mut self, world_pt: Vec2Fp) -> bool {
        self.focus = FocusField::None;
        // 1. Prioritize IK handles within 18px when IK is enabled
        if self.ik_enabled {
            let mut best_ik = None;
            let mut best_d = px_to_fp(18);
            for (i, ik) in self.ik_constraints.iter().enumerate() {
                let d = dist_fp(world_pt, ik.target);
                if d <= best_d {
                    best_d = d;
                    best_ik = Some(i);
                }
            }
            if let Some(ik_idx) = best_ik {
                self.selected_ik = ik_idx;
                self.selected_bone = self.ik_constraints[ik_idx].child_bone;
                self.drag = Some(StageDrag::IkHandle {
                    ik_idx,
                    snapshot_taken: false,
                });
                self.status = format!("Dragging IK handle: {}", self.ik_constraints[ik_idx].label);
                return true;
            }
        }

        // 2. Otherwise pick nearest bone midpoint/origin within 22px for direct FK rotation
        let mut best_bone = None;
        let mut best_d = px_to_fp(22);
        for (i, wb) in self.world_pose.iter().enumerate() {
            let mid = Vec2Fp::new((wb.orig.x + wb.tip.x) / 2, (wb.orig.y + wb.tip.y) / 2);
            let d = dist_fp(world_pt, mid).min(dist_fp(world_pt, wb.orig));
            if d <= best_d {
                best_d = d;
                best_bone = Some(i);
            }
        }
        if let Some(bidx) = best_bone {
            self.selected_bone = bidx;
            let wb = self.world_pose[bidx];
            let ang = atan2_cdeg(
                (world_pt.y - wb.orig.y) as i64,
                (world_pt.x - wb.orig.x) as i64,
            );
            self.drag = Some(StageDrag::RotateBone {
                bone_idx: bidx,
                start_angle_cdeg: ang,
                orig_rot_cdeg: self.bones[bidx].rot_cdeg,
                snapshot_taken: false,
            });
            self.status = format!("Selected '{}' — drag to rotate", self.bones[bidx].name);
            return true;
        }
        false
    }

    pub fn update_stage_drag(&mut self, world_pt: Vec2Fp) -> bool {
        let Some(drag) = self.drag else {
            return false;
        };
        match drag {
            StageDrag::IkHandle {
                ik_idx,
                snapshot_taken,
            } => {
                if !snapshot_taken {
                    self.push_undo();
                    self.drag = Some(StageDrag::IkHandle {
                        ik_idx,
                        snapshot_taken: true,
                    });
                }
                self.set_ik_target(ik_idx, world_pt, false);
                true
            }
            StageDrag::RotateBone {
                bone_idx,
                start_angle_cdeg,
                orig_rot_cdeg,
                snapshot_taken,
            } => {
                if bone_idx >= self.world_pose.len() {
                    return false;
                }
                if !snapshot_taken {
                    self.push_undo();
                    self.drag = Some(StageDrag::RotateBone {
                        bone_idx,
                        start_angle_cdeg,
                        orig_rot_cdeg,
                        snapshot_taken: true,
                    });
                }
                let orig = self.world_pose[bone_idx].orig;
                let cur_ang = atan2_cdeg((world_pt.y - orig.y) as i64, (world_pt.x - orig.x) as i64);
                let delta = normalize_cdeg(cur_ang - start_angle_cdeg);
                self.bones[bone_idx].rot_cdeg = normalize_cdeg(orig_rot_cdeg + delta);
                self.recompute_pose(true);
                self.status = format!(
                    "Rotate '{}' -> {}°",
                    self.bones[bone_idx].name,
                    self.bones[bone_idx].rot_cdeg / 100
                );
                true
            }
        }
    }

    pub fn finish_stage_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    // ========================================================================
    // Spine-Compatible Exports & Filesystem I/O
    // ========================================================================

    pub fn stem_path(&self) -> String {
        let p = self.file_path.trim();
        let base = if p.is_empty() { "/home/rig" } else { p };
        if let Some(s) = base.strip_suffix(".skel.json") {
            String::from(s)
        } else if let Some(s) = base.strip_suffix(".json") {
            String::from(s)
        } else {
            String::from(base)
        }
    }

    pub fn render_skel_json(&self) -> String {
        export_spine_skel_json(&self.bones, &self.ik_constraints, &self.clips)
    }

    pub fn render_atlas(&self) -> Option<(String, Vec<u8>)> {
        let stem = self.stem_path();
        let img_name = stem.rsplit('/').next().unwrap_or("rig");
        export_texture_atlas(&format!("{img_name}.png"))
    }

    pub fn render_gif(&self) -> Option<Vec<u8>> {
        export_animated_gif(
            &self.bones,
            self.active_clip(),
            self.skin,
            false,
            self.show_mesh,
        )
    }

    pub fn render_spritesheet(&self) -> Option<(u32, u32, Vec<u8>)> {
        export_spritesheet_png(
            &self.bones,
            self.active_clip(),
            self.skin,
            false,
            self.show_mesh,
        )
    }

    pub fn export_skel_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = format!("{}.skel.json", self.stem_path());
        let json = self.render_skel_json();
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log.log_error(0, 0, "export.skel", &path, &e);
            return Err(e);
        }
        self.dirty = false;
        let detail = format!("{}B", json.len());
        self.sem_log
            .log_file(0, LogActor::App, "export.skel", &path, &detail);
        self.status = format!("Exported Spine JSON: {path} ({} B)", json.len());
        Ok(path)
    }

    pub fn load_skel_from_fs<F: FsBackend>(&mut self, fs: &F) -> Result<usize, String> {
        let path = format!("{}.skel.json", self.stem_path());
        let bytes = match fs.read_file(&path, 4 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(0, 0, "load.skel", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8");
                self.sem_log.log_error(0, 0, "load.skel", &path, &err);
                return Err(err);
            }
        };
        self.push_undo();
        let n = match apply_spine_skel_json(text, &mut self.bones) {
            Ok(n) => n,
            Err(e) => {
                self.sem_log.log_error(0, 0, "load.skel", &path, &e);
                return Err(e);
            }
        };
        self.recompute_pose(true);
        self.dirty = false;
        let detail = format!("{n} bones");
        self.sem_log
            .log_file(0, LogActor::App, "load.skel", &path, &detail);
        self.status = format!("Loaded {n} bones from {path}");
        Ok(n)
    }

    pub fn export_atlas_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(String, String), String> {
        let stem = self.stem_path();
        let atlas_path = format!("{stem}.atlas");
        let png_path = format!("{stem}.png");
        let Some((desc, png)) = self.render_atlas() else {
            let err = String::from("Atlas packing failed");
            self.sem_log.log_error(0, 0, "export.atlas", &atlas_path, &err);
            return Err(err);
        };
        if let Err(e) = fs.write_file(&atlas_path, desc.as_bytes()) {
            self.sem_log.log_error(0, 0, "export.atlas", &atlas_path, &e);
            return Err(e);
        }
        if let Err(e) = fs.write_file(&png_path, &png) {
            self.sem_log.log_error(0, 0, "export.atlas", &png_path, &e);
            return Err(e);
        }
        let detail = format!("{} KiB", png.len() / 1024);
        self.sem_log
            .log_file(0, LogActor::App, "export.atlas", &atlas_path, &detail);
        self.status = format!(
            "Exported Atlas: {atlas_path} + {png_path} ({} KiB)",
            png.len() / 1024
        );
        Ok((atlas_path, png_path))
    }

    pub fn export_gif_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = format!("{}_anim.gif", self.stem_path());
        let Some(gif) = self.render_gif() else {
            let err = String::from("GIF encoding failed");
            self.sem_log.log_error(0, 0, "export.gif", &path, &err);
            return Err(err);
        };
        if let Err(e) = fs.write_file(&path, &gif) {
            self.sem_log.log_error(0, 0, "export.gif", &path, &e);
            return Err(e);
        }
        let detail = format!("{} frames, {} KiB", self.active_clip().frame_count, gif.len() / 1024);
        self.sem_log
            .log_file(0, LogActor::App, "export.gif", &path, &detail);
        self.status = format!(
            "Exported GIF89a: {path} ({} frames, {} KiB)",
            self.active_clip().frame_count,
            gif.len() / 1024
        );
        Ok(path)
    }

    pub fn export_sheet_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = format!("{}_sheet.png", self.stem_path());
        let Some((w, h, png)) = self.render_spritesheet() else {
            let err = String::from("Spritesheet encoding failed");
            self.sem_log.log_error(0, 0, "export.sheet", &path, &err);
            return Err(err);
        };
        if let Err(e) = fs.write_file(&path, &png) {
            self.sem_log.log_error(0, 0, "export.sheet", &path, &e);
            return Err(e);
        }
        let detail = format!("{w}x{h}, {} KiB", png.len() / 1024);
        self.sem_log
            .log_file(0, LogActor::App, "export.sheet", &path, &detail);
        self.status = format!(
            "Exported Spritesheet: {path} ({w}x{h}, {} KiB)",
            png.len() / 1024
        );
        Ok(path)
    }
}
