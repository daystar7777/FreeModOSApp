//! PoseSketch — 18-Joint Hierarchical 3D Forward-Kinematics Skeleton & 8 Artist Pose Presets.
//!
//! Pure Q12 integer math (`4096 = 1.0 head unit`).
//! Standing figure proportions follow the classic 7.5-head artist canon (`y = 0..30720`).

use crate::math3d::{Mat3, Vec3, Q12};

pub const JOINT_COUNT: usize = 18;

// Stable joint indices (topological order: parent always has a smaller index than child!)
pub const J_ROOT: usize = 0;
pub const J_PELVIS: usize = 1;
pub const J_SPINE: usize = 2;
pub const J_CHEST: usize = 3;
pub const J_NECK: usize = 4;
pub const J_HEAD: usize = 5;
pub const J_L_SHOULDER: usize = 6;
pub const J_L_ELBOW: usize = 7;
pub const J_L_WRIST: usize = 8;
pub const J_R_SHOULDER: usize = 9;
pub const J_R_ELBOW: usize = 10;
pub const J_R_WRIST: usize = 11;
pub const J_L_HIP: usize = 12;
pub const J_L_KNEE: usize = 13;
pub const J_L_ANKLE: usize = 14;
pub const J_R_HIP: usize = 15;
pub const J_R_KNEE: usize = 16;
pub const J_R_ANKLE: usize = 17;

/// UI display order in the 2×9 anatomical inspector grid (center chain + L/R pairs).
pub const JOINT_UI_ORDER: [usize; JOINT_COUNT] = [
    J_ROOT,       J_PELVIS,
    J_SPINE,      J_CHEST,
    J_NECK,       J_HEAD,
    J_L_SHOULDER, J_R_SHOULDER,
    J_L_ELBOW,    J_R_ELBOW,
    J_L_WRIST,    J_R_WRIST,
    J_L_HIP,      J_R_HIP,
    J_L_KNEE,     J_R_KNEE,
    J_L_ANKLE,    J_R_ANKLE,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JointSpec {
    pub name: &'static str,
    pub parent: Option<usize>,
    /// Local bone offset from parent joint in Q12 head units (`4096 = 1.0 H`).
    pub offset: Vec3,
    /// Mirror partner index (`self` for centerline joints).
    pub mirror: usize,
    /// Ball-joint radius in Q12 head units.
    pub ball_r: i32,
}

/// Exact 7.5-head anatomical rest skeleton offsets (standing height = 30720 = 7.5H):
/// - Root/Pelvis baseline at `y ≈ 4.00 H` (`16384`)
/// - Hip sockets at `y = 3.85 H` (`-0.15 H` from Pelvis, `±0.46 H` X)
/// - Knees at `y = 2.00 H` (`-1.85 H` from Hip)
/// - Ankles at `y = 0.35 H` (`-1.65 H` from Knee)
/// - Foot soles extend `-0.35 H` below Ankle -> touches `y = 0.00 H`!
/// - Spine at `y = 4.75 H` (`+0.75 H` from Pelvis)
/// - Chest at `y = 5.85 H` (`+1.10 H` from Spine)
/// - Shoulders at `y = 6.05 H` (`+0.20 H` from Chest, `±0.86 H` X)
/// - Elbows at `y = 4.70 H` (`-1.35 H` from Shoulder)
/// - Wrists at `y = 3.50 H` (`-1.20 H` from Elbow)
/// - Neck at `y = 6.22 H` (`+0.37 H` from Chest)
/// - Head center at `y = 6.95 H` (`+0.73 H` from Neck), crown `+0.55 H` -> `y = 7.50 H` (`30720`)!
pub const JOINT_SPECS: [JointSpec; JOINT_COUNT] = [
    JointSpec {
        name: "Root/Twist",
        parent: None,
        offset: Vec3::ZERO,
        mirror: J_ROOT,
        ball_r: 720,
    },
    JointSpec {
        name: "Pelvis",
        parent: Some(J_ROOT),
        offset: Vec3::new(0, 0, 0),
        mirror: J_PELVIS,
        ball_r: 920,
    },
    JointSpec {
        name: "Spine",
        parent: Some(J_PELVIS),
        offset: Vec3::new(0, 3072, 0), // +0.75 H
        mirror: J_SPINE,
        ball_r: 860,
    },
    JointSpec {
        name: "Chest",
        parent: Some(J_SPINE),
        offset: Vec3::new(0, 4506, 0), // +1.10 H
        mirror: J_CHEST,
        ball_r: 960,
    },
    JointSpec {
        name: "Neck",
        parent: Some(J_CHEST),
        offset: Vec3::new(0, 1516, 0), // +0.37 H
        mirror: J_NECK,
        ball_r: 580,
    },
    JointSpec {
        name: "Head",
        parent: Some(J_NECK),
        offset: Vec3::new(0, 2990, 0), // +0.73 H (center of cranium at ~6.95 H)
        mirror: J_HEAD,
        ball_r: 1516, // ~0.37 H cranium radius
    },
    // Left arm (+X)
    JointSpec {
        name: "L.Shoulder",
        parent: Some(J_CHEST),
        offset: Vec3::new(3522, 819, 0), // +0.86 H X, +0.20 H Y
        mirror: J_R_SHOULDER,
        ball_r: 820,
    },
    JointSpec {
        name: "L.Elbow",
        parent: Some(J_L_SHOULDER),
        offset: Vec3::new(0, -5530, 0), // -1.35 H
        mirror: J_R_ELBOW,
        ball_r: 590,
    },
    JointSpec {
        name: "L.Wrist",
        parent: Some(J_L_ELBOW),
        offset: Vec3::new(0, -4915, 0), // -1.20 H
        mirror: J_R_WRIST,
        ball_r: 430,
    },
    // Right arm (-X)
    JointSpec {
        name: "R.Shoulder",
        parent: Some(J_CHEST),
        offset: Vec3::new(-3522, 819, 0), // -0.86 H X, +0.20 H Y
        mirror: J_L_SHOULDER,
        ball_r: 820,
    },
    JointSpec {
        name: "R.Elbow",
        parent: Some(J_R_SHOULDER),
        offset: Vec3::new(0, -5530, 0), // -1.35 H
        mirror: J_L_ELBOW,
        ball_r: 590,
    },
    JointSpec {
        name: "R.Wrist",
        parent: Some(J_R_ELBOW),
        offset: Vec3::new(0, -4915, 0), // -1.20 H
        mirror: J_L_WRIST,
        ball_r: 430,
    },
    // Left leg (+X)
    JointSpec {
        name: "L.Hip",
        parent: Some(J_PELVIS),
        offset: Vec3::new(1884, -614, 0), // +0.46 H X, -0.15 H Y
        mirror: J_R_HIP,
        ball_r: 920,
    },
    JointSpec {
        name: "L.Knee",
        parent: Some(J_L_HIP),
        offset: Vec3::new(0, -7578, 0), // -1.85 H
        mirror: J_R_KNEE,
        ball_r: 720,
    },
    JointSpec {
        name: "L.Ankle",
        parent: Some(J_L_KNEE),
        offset: Vec3::new(0, -6758, 0), // -1.65 H
        mirror: J_R_ANKLE,
        ball_r: 520,
    },
    // Right leg (-X)
    JointSpec {
        name: "R.Hip",
        parent: Some(J_PELVIS),
        offset: Vec3::new(-1884, -614, 0), // -0.46 H X, -0.15 H Y
        mirror: J_L_HIP,
        ball_r: 920,
    },
    JointSpec {
        name: "R.Knee",
        parent: Some(J_R_HIP),
        offset: Vec3::new(0, -7578, 0), // -1.85 H
        mirror: J_L_KNEE,
        ball_r: 720,
    },
    JointSpec {
        name: "R.Ankle",
        parent: Some(J_R_KNEE),
        offset: Vec3::new(0, -6758, 0), // -1.65 H
        mirror: J_L_ANKLE,
        ball_r: 520,
    },
];

/// Local Euler angles (in integer degrees) for a single joint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JointAngles {
    pub pitch: i16, // X
    pub yaw: i16,   // Y
    pub roll: i16,  // Z
}

impl JointAngles {
    pub const ZERO: Self = Self { pitch: 0, yaw: 0, roll: 0 };

    #[inline]
    pub const fn new(pitch: i16, yaw: i16, roll: i16) -> Self {
        Self { pitch, yaw, roll }
    }

    #[inline]
    pub fn clamped(self) -> Self {
        Self {
            pitch: self.pitch.clamp(-175, 175),
            yaw: self.yaw.clamp(-175, 175),
            roll: self.roll.clamp(-175, 175),
        }
    }

    #[inline]
    pub const fn mirrored(self) -> Self {
        Self {
            pitch: self.pitch,
            yaw: -self.yaw,
            roll: -self.roll,
        }
    }
}

/// Complete 18-joint pose state + optional airborne vertical lift (Q12 head units).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoseData {
    pub angles: [JointAngles; JOINT_COUNT],
    /// Vertical lift above the studio floor (`0` = planted on floor, `>0` = jumping/airborne).
    pub air_lift: i32,
}

impl PoseData {
    pub const fn zero() -> Self {
        Self {
            angles: [JointAngles::ZERO; JOINT_COUNT],
            air_lift: 0,
        }
    }

    /// Exact mathematical Left ↔ Right mirror across the YZ symmetry plane.
    pub fn mirror_lr(&mut self) {
        let orig = self.angles;
        for i in 0..JOINT_COUNT {
            let partner = JOINT_SPECS[i].mirror;
            self.angles[i] = orig[partner].mirrored();
        }
    }
}

/// Evaluated world-space pose for all 18 joints plus anatomical extremity tips.
#[derive(Debug, Clone, Copy)]
pub struct EvaluatedPose {
    pub pos: [Vec3; JOINT_COUNT],
    pub rot: [Mat3; JOINT_COUNT],
    /// Sculpted extremities computed from leaf joint orientations:
    pub head_crown: Vec3,
    pub head_chin: Vec3,
    pub head_nose: Vec3,
    pub l_hand_tip: Vec3,
    pub r_hand_tip: Vec3,
    pub l_heel: Vec3,
    pub l_toe: Vec3,
    pub r_heel: Vec3,
    pub r_toe: Vec3,
}

impl EvaluatedPose {
    /// Evaluate hierarchical 3D Forward Kinematics in pure Q12 integer math.
    /// Automatically plants the lowest foot point onto `y = 0` plus `pose.air_lift`.
    pub fn evaluate(pose: &PoseData) -> Self {
        let mut pos = [Vec3::ZERO; JOINT_COUNT];
        let mut rot = [Mat3::IDENTITY; JOINT_COUNT];

        // Start Root at canonical pelvis height (4.00 H = 16384)
        let base_root_y = 4 * Q12;
        pos[J_ROOT] = Vec3::new(0, base_root_y, 0);
        let r0 = pose.angles[J_ROOT];
        rot[J_ROOT] = Mat3::from_euler_deg(r0.pitch as i32, r0.yaw as i32, r0.roll as i32);

        for i in 1..JOINT_COUNT {
            let spec = JOINT_SPECS[i];
            let p = spec.parent.unwrap_or(0);
            let parent_rot = rot[p];
            let world_off = parent_rot.mul_vec(spec.offset);
            pos[i] = pos[p].add(world_off);
            let a = pose.angles[i];
            let local_rot = Mat3::from_euler_deg(a.pitch as i32, a.yaw as i32, a.roll as i32);
            rot[i] = parent_rot.mul(local_rot);
        }

        // Compute anatomical extremity endpoints in world space
        let head_crown = pos[J_HEAD].add(rot[J_HEAD].mul_vec(Vec3::new(0, 2252, 0))); // +0.55 H
        let head_chin = pos[J_HEAD].add(rot[J_HEAD].mul_vec(Vec3::new(0, -1843, 614))); // -0.45 H, +0.15 H Z
        let head_nose = pos[J_HEAD].add(rot[J_HEAD].mul_vec(Vec3::new(0, -164, 1760))); // forward +Z face nose cue

        let l_hand_tip = pos[J_L_WRIST].add(rot[J_L_WRIST].mul_vec(Vec3::new(0, -2458, 120))); // -0.60 H
        let r_hand_tip = pos[J_R_WRIST].add(rot[J_R_WRIST].mul_vec(Vec3::new(0, -2458, 120)));

        // Foot geometry relative to ankle: heel down-back, toe down-forward (+Z)
        let heel_off = Vec3::new(0, -1065, -492);
        let toe_off = Vec3::new(0, -1065, 2949); // +0.72 H forward toe
        let sole_r = 368; // foot sole pad radius (~0.09 H; 1065 + 368 = 1433 ≈ 0.35 H)

        let l_heel = pos[J_L_ANKLE].add(rot[J_L_ANKLE].mul_vec(heel_off));
        let l_toe = pos[J_L_ANKLE].add(rot[J_L_ANKLE].mul_vec(toe_off));
        let r_heel = pos[J_R_ANKLE].add(rot[J_R_ANKLE].mul_vec(heel_off));
        let r_toe = pos[J_R_ANKLE].add(rot[J_R_ANKLE].mul_vec(toe_off));

        // Ground-contact calibration: shift Y so lowest foot sole touches y = air_lift
        let min_foot_y = (l_heel.y - sole_r)
            .min(l_toe.y - sole_r)
            .min(r_heel.y - sole_r)
            .min(r_toe.y - sole_r);
        let shift_y = pose.air_lift - min_foot_y;

        if shift_y != 0 {
            for pt in &mut pos {
                pt.y += shift_y;
            }
        }
        let sh = |v: Vec3| Vec3::new(v.x, v.y + shift_y, v.z);

        Self {
            pos,
            rot,
            head_crown: sh(head_crown),
            head_chin: sh(head_chin),
            head_nose: sh(head_nose),
            l_hand_tip: sh(l_hand_tip),
            r_hand_tip: sh(r_hand_tip),
            l_heel: sh(l_heel),
            l_toe: sh(l_toe),
            r_heel: sh(r_heel),
            r_toe: sh(r_toe),
        }
    }
}

/// 8 Classic Artist Pose Presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PosePreset {
    HeroAction,
    Standing,
    Running,
    SwordSlash,
    Sitting,
    Crouch,
    Jump,
    TPose,
}

impl PosePreset {
    pub const ALL: [Self; 8] = [
        Self::HeroAction,
        Self::Standing,
        Self::Running,
        Self::SwordSlash,
        Self::Sitting,
        Self::Crouch,
        Self::Jump,
        Self::TPose,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::HeroAction => "Hero Action",
            Self::Standing => "Standing",
            Self::Running => "Running",
            Self::SwordSlash => "Sword Slash",
            Self::Sitting => "Sitting",
            Self::Crouch => "Crouch",
            Self::Jump => "Jump",
            Self::TPose => "T-Pose",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::HeroAction => "Hero Act",
            Self::Standing => "Standing",
            Self::Running => "Running",
            Self::SwordSlash => "Slash",
            Self::Sitting => "Sitting",
            Self::Crouch => "Crouch",
            Self::Jump => "Jump",
            Self::TPose => "T-Pose",
        }
    }

    pub fn from_name_fuzzy(s: &str) -> Option<Self> {
        let lower = s.trim();
        for p in Self::ALL {
            if p.name().eq_ignore_ascii_case(lower) || p.short_label().eq_ignore_ascii_case(lower) {
                return Some(p);
            }
        }
        if lower.eq_ignore_ascii_case("hero") {
            return Some(Self::HeroAction);
        }
        if lower.eq_ignore_ascii_case("sword") {
            return Some(Self::SwordSlash);
        }
        if lower.eq_ignore_ascii_case("tpose") || lower.eq_ignore_ascii_case("t") {
            return Some(Self::TPose);
        }
        None
    }

    pub fn pose_data(self) -> PoseData {
        let mut p = PoseData::zero();
        let a = &mut p.angles;
        match self {
            Self::HeroAction => {
                // Dynamic 3/4 superhero action lunge & contrapposto guard
                a[J_ROOT] = JointAngles::new(4, -14, 0);
                a[J_PELVIS] = JointAngles::new(8, -18, 6);
                a[J_SPINE] = JointAngles::new(10, 14, -4);
                a[J_CHEST] = JointAngles::new(8, 22, -6);
                a[J_NECK] = JointAngles::new(-8, -10, 4);
                a[J_HEAD] = JointAngles::new(-6, -14, -4);

                a[J_L_SHOULDER] = JointAngles::new(-64, -14, 42);
                a[J_L_ELBOW] = JointAngles::new(-92, 0, -18);
                a[J_L_WRIST] = JointAngles::new(8, 0, -10);

                a[J_R_SHOULDER] = JointAngles::new(28, 22, -56);
                a[J_R_ELBOW] = JointAngles::new(-74, 0, 14);
                a[J_R_WRIST] = JointAngles::new(-12, 0, 10);

                a[J_L_HIP] = JointAngles::new(-48, 12, 16);
                a[J_L_KNEE] = JointAngles::new(56, 0, 0);
                a[J_L_ANKLE] = JointAngles::new(-16, 0, -8);

                a[J_R_HIP] = JointAngles::new(28, -14, -18);
                a[J_R_KNEE] = JointAngles::new(22, 0, 0);
                a[J_R_ANKLE] = JointAngles::new(-22, 0, 10);
                p.air_lift = 0;
            }
            Self::Standing => {
                // Classic contrapposto standing study (aligns directly with 7.5H guide)
                a[J_PELVIS] = JointAngles::new(0, -6, 4);
                a[J_SPINE] = JointAngles::new(2, 4, -2);
                a[J_CHEST] = JointAngles::new(-2, 6, -3);
                a[J_NECK] = JointAngles::new(0, -4, 1);
                a[J_HEAD] = JointAngles::new(2, -6, 2);

                a[J_L_SHOULDER] = JointAngles::new(4, 0, 12);
                a[J_L_ELBOW] = JointAngles::new(-18, 0, 0);
                a[J_L_WRIST] = JointAngles::new(0, 0, -4);

                a[J_R_SHOULDER] = JointAngles::new(-6, 0, -14);
                a[J_R_ELBOW] = JointAngles::new(-22, 0, 0);
                a[J_R_WRIST] = JointAngles::new(0, 0, 4);

                a[J_L_HIP] = JointAngles::new(-6, 6, 7);
                a[J_L_KNEE] = JointAngles::new(8, 0, 0);
                a[J_L_ANKLE] = JointAngles::new(-2, 0, -4);

                a[J_R_HIP] = JointAngles::new(5, -6, -5);
                a[J_R_KNEE] = JointAngles::new(4, 0, 0);
                a[J_R_ANKLE] = JointAngles::new(-6, 0, 4);
                p.air_lift = 0;
            }
            Self::Running => {
                // Full athletic forward sprint stride
                a[J_ROOT] = JointAngles::new(16, 0, 0);
                a[J_PELVIS] = JointAngles::new(4, 18, -5);
                a[J_SPINE] = JointAngles::new(8, -12, 3);
                a[J_CHEST] = JointAngles::new(6, -24, 4);
                a[J_NECK] = JointAngles::new(-12, 8, -2);
                a[J_HEAD] = JointAngles::new(-10, 10, 0);

                a[J_L_SHOULDER] = JointAngles::new(52, 0, 14);
                a[J_L_ELBOW] = JointAngles::new(-95, 0, 0);
                a[J_R_SHOULDER] = JointAngles::new(-62, 0, -16);
                a[J_R_ELBOW] = JointAngles::new(-105, 0, 0);

                a[J_L_HIP] = JointAngles::new(-62, 0, 6);
                a[J_L_KNEE] = JointAngles::new(68, 0, 0);
                a[J_L_ANKLE] = JointAngles::new(-10, 0, 0);

                a[J_R_HIP] = JointAngles::new(44, 0, -6);
                a[J_R_KNEE] = JointAngles::new(52, 0, 0);
                a[J_R_ANKLE] = JointAngles::new(28, 0, 0);
                p.air_lift = 900;
            }
            Self::SwordSlash => {
                // Sweeping overhead diagonal sword slash
                a[J_ROOT] = JointAngles::new(4, -22, 0);
                a[J_PELVIS] = JointAngles::new(6, -20, 4);
                a[J_SPINE] = JointAngles::new(12, 18, -6);
                a[J_CHEST] = JointAngles::new(10, 28, -8);
                a[J_NECK] = JointAngles::new(-10, -14, 4);
                a[J_HEAD] = JointAngles::new(-6, -16, 0);

                a[J_R_SHOULDER] = JointAngles::new(-28, -14, -142);
                a[J_R_ELBOW] = JointAngles::new(-32, 0, 18);
                a[J_R_WRIST] = JointAngles::new(-16, 0, 15);

                a[J_L_SHOULDER] = JointAngles::new(-72, 16, 48);
                a[J_L_ELBOW] = JointAngles::new(-68, 0, -20);
                a[J_L_WRIST] = JointAngles::new(10, 0, -15);

                a[J_L_HIP] = JointAngles::new(-44, 16, 18);
                a[J_L_KNEE] = JointAngles::new(52, 0, 0);
                a[J_L_ANKLE] = JointAngles::new(-14, 0, -8);

                a[J_R_HIP] = JointAngles::new(30, -18, -18);
                a[J_R_KNEE] = JointAngles::new(24, 0, 0);
                a[J_R_ANKLE] = JointAngles::new(-24, 0, 8);
                p.air_lift = 0;
            }
            Self::Sitting => {
                // Seated studio study
                a[J_PELVIS] = JointAngles::new(-8, 0, 0);
                a[J_SPINE] = JointAngles::new(10, 0, 0);
                a[J_CHEST] = JointAngles::new(8, 6, 0);
                a[J_NECK] = JointAngles::new(-4, -4, 0);
                a[J_HEAD] = JointAngles::new(4, -6, 3);

                a[J_L_SHOULDER] = JointAngles::new(-28, 0, 12);
                a[J_L_ELBOW] = JointAngles::new(-58, 0, -10);
                a[J_L_WRIST] = JointAngles::new(10, 0, 0);

                a[J_R_SHOULDER] = JointAngles::new(-24, 0, -14);
                a[J_R_ELBOW] = JointAngles::new(-64, 0, 12);
                a[J_R_WRIST] = JointAngles::new(10, 0, 0);

                a[J_L_HIP] = JointAngles::new(-88, 8, 10);
                a[J_L_KNEE] = JointAngles::new(92, 0, 0);
                a[J_L_ANKLE] = JointAngles::new(-6, 0, 0);

                a[J_R_HIP] = JointAngles::new(-84, -8, -10);
                a[J_R_KNEE] = JointAngles::new(86, 0, 0);
                a[J_R_ANKLE] = JointAngles::new(-4, 0, 0);
                p.air_lift = 0;
            }
            Self::Crouch => {
                // Low coiled crouch / landing pose
                a[J_ROOT] = JointAngles::new(0, 8, 0);
                a[J_PELVIS] = JointAngles::new(18, -10, 0);
                a[J_SPINE] = JointAngles::new(24, 6, 0);
                a[J_CHEST] = JointAngles::new(18, 8, 0);
                a[J_NECK] = JointAngles::new(-24, -6, 0);
                a[J_HEAD] = JointAngles::new(-22, -8, 0);

                a[J_L_SHOULDER] = JointAngles::new(-50, 0, 22);
                a[J_L_ELBOW] = JointAngles::new(-55, 0, -10);
                a[J_L_WRIST] = JointAngles::new(25, 0, 0);

                a[J_R_SHOULDER] = JointAngles::new(35, 0, -32);
                a[J_R_ELBOW] = JointAngles::new(-70, 0, 0);

                a[J_L_HIP] = JointAngles::new(-105, 16, 18);
                a[J_L_KNEE] = JointAngles::new(122, 0, 0);
                a[J_L_ANKLE] = JointAngles::new(-34, 0, 0);

                a[J_R_HIP] = JointAngles::new(-72, -14, -18);
                a[J_R_KNEE] = JointAngles::new(118, 0, 0);
                a[J_R_ANKLE] = JointAngles::new(-10, 0, 0);
                p.air_lift = 0;
            }
            Self::Jump => {
                // Dynamic mid-air leap (detached above directional floor shadow)
                a[J_ROOT] = JointAngles::new(-8, -10, 0);
                a[J_PELVIS] = JointAngles::new(-10, 12, -4);
                a[J_SPINE] = JointAngles::new(-8, -8, 4);
                a[J_CHEST] = JointAngles::new(-10, -12, 6);
                a[J_NECK] = JointAngles::new(10, 8, -2);
                a[J_HEAD] = JointAngles::new(8, 10, -4);

                a[J_L_SHOULDER] = JointAngles::new(-145, 0, 34);
                a[J_L_ELBOW] = JointAngles::new(-24, 0, 0);
                a[J_R_SHOULDER] = JointAngles::new(28, 0, -42);
                a[J_R_ELBOW] = JointAngles::new(-80, 0, 0);

                a[J_L_HIP] = JointAngles::new(-78, 8, 10);
                a[J_L_KNEE] = JointAngles::new(108, 0, 0);
                a[J_L_ANKLE] = JointAngles::new(28, 0, 0);

                a[J_R_HIP] = JointAngles::new(28, -8, -12);
                a[J_R_KNEE] = JointAngles::new(58, 0, 0);
                a[J_R_ANKLE] = JointAngles::new(36, 0, 0);
                p.air_lift = 2800; // ~0.68 H airborne
            }
            Self::TPose => {
                // Exact symmetric 3D rigging T-Pose
                a[J_L_SHOULDER] = JointAngles::new(0, 0, 90);
                a[J_R_SHOULDER] = JointAngles::new(0, 0, -90);
                a[J_L_HIP] = JointAngles::new(0, 0, 3);
                a[J_R_HIP] = JointAngles::new(0, 0, -3);
                p.air_lift = 0;
            }
        }
        p
    }
}

/// Limb bone connections `(parent, child)` for wireframe skeleton and SVG guides.
pub const SKELETON_BONES: [(usize, usize); 16] = [
    (J_PELVIS, J_SPINE),
    (J_SPINE, J_CHEST),
    (J_CHEST, J_NECK),
    (J_NECK, J_HEAD),
    (J_CHEST, J_L_SHOULDER),
    (J_L_SHOULDER, J_L_ELBOW),
    (J_L_ELBOW, J_L_WRIST),
    (J_CHEST, J_R_SHOULDER),
    (J_R_SHOULDER, J_R_ELBOW),
    (J_R_ELBOW, J_R_WRIST),
    (J_PELVIS, J_L_HIP),
    (J_L_HIP, J_L_KNEE),
    (J_L_KNEE, J_L_ANKLE),
    (J_PELVIS, J_R_HIP),
    (J_R_HIP, J_R_KNEE),
    (J_R_KNEE, J_R_ANKLE),
];
