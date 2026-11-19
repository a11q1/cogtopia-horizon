//! Test-only flat world implementing [`PhysicsWorld`].
//!
//! It is deliberately not a physics engine: one rigid body, a horizontal ground
//! plane, optional raised patches ("bumps"), and semi-implicit Euler
//! integration. Ground contact is **not** resolved by the world: the only
//! vertical support a vehicle gets is the normal force its wheels apply. That is
//! exactly what the suspension tests need, and it keeps the fake honest — if the
//! wheel model produces no force, the body falls through the plane.
//!
//! The body's centre of mass is the body origin, so `apply_force_at` torques are
//! taken about the COM. The inertia is that of a 4.0 × 1.2 × 1.8 m solid box of
//! the requested mass.

use cogtopia_physics_api::{
    BlockCollider, BodyDesc, BodyId, BodyKind, BodySnapshot, BodyState, MassProperties,
    PhysicsError, PhysicsWorld, RayFilter, RayHit, StepConfig, WorldSnapshot,
};
use glam::{DMat3, DQuat, DVec3, IVec3};

/// A raised horizontal patch of ground.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bump {
    /// Patch centre on X.
    pub centre_x: f64,
    /// Patch centre on Z.
    pub centre_z: f64,
    /// Half extent on X.
    pub half_x: f64,
    /// Half extent on Z.
    pub half_z: f64,
    /// Top surface height.
    pub height: f64,
}

/// One-body fake world with a flat ground plane.
pub struct FlatWorld {
    id: BodyId,
    desc: BodyDesc,
    state: BodyState,
    inertia: DMat3,
    inverse_inertia: DMat3,
    force: DVec3,
    torque: DVec3,
    frozen: bool,
    time: f64,
    ground: f64,
    bumps: Vec<Bump>,
}

impl FlatWorld {
    /// A dynamic box body of `mass` kg, resting at the origin.
    pub fn new(mass: f64, id: BodyId) -> Self {
        let extents = DVec3::new(4.0, 1.2, 1.8);
        let volume = extents.x * extents.y * extents.z;
        let block = BlockCollider {
            block: IVec3::ZERO,
            min: -extents * 0.5,
            max: extents * 0.5,
            friction: 0.6,
            restitution: 0.0,
            density: mass / volume,
        };
        let mut desc = BodyDesc::from_blocks(None, DVec3::ZERO, DQuat::IDENTITY, IVec3::ZERO, []);
        desc.blocks.push(block);
        let props = desc.mass_properties().unwrap_or_else(|| MassProperties {
            mass,
            centre_of_mass: DVec3::ZERO,
            inertia: DMat3::IDENTITY * mass,
        });
        let inertia = props.inertia_about_com();
        Self {
            id,
            desc,
            state: BodyState {
                translation: DVec3::ZERO,
                rotation: DQuat::IDENTITY,
                linear_velocity: DVec3::ZERO,
                angular_velocity: DVec3::ZERO,
                mass: props.mass,
                asleep: false,
            },
            inertia,
            inverse_inertia: inertia.inverse(),
            force: DVec3::ZERO,
            torque: DVec3::ZERO,
            frozen: false,
            time: 0.0,
            ground: 0.0,
            bumps: Vec::new(),
        }
    }

    /// Places the body at height `y`, nose toward world `+X`, moving forward at
    /// `forward_speed` m/s.
    pub fn place(&mut self, y: f64, forward_speed: f64) {
        self.state.translation = DVec3::new(0.0, y, 0.0);
        self.state.rotation = DQuat::IDENTITY;
        self.state.linear_velocity = DVec3::X * forward_speed;
        self.state.angular_velocity = DVec3::ZERO;
    }

    /// Current body state.
    pub fn body_state(&self) -> BodyState {
        self.state
    }

    /// Replaces the linear velocity without touching the pose, for lateral and
    /// rolling drag tests. Non-finite input is ignored.
    pub fn set_linear_velocity(&mut self, velocity: DVec3) {
        if velocity.is_finite() {
            self.state.linear_velocity = velocity;
        }
    }

    /// Current linear velocity.
    pub fn velocity(&self) -> DVec3 {
        self.state.linear_velocity
    }

    /// Yaw rate about world up, rad/s.
    pub fn yaw_rate(&self) -> f64 {
        self.state.angular_velocity.dot(DVec3::Y)
    }

    /// Total force recorded since the last world step.
    pub fn applied_force(&self) -> DVec3 {
        self.force
    }

    /// Total torque recorded since the last world step.
    pub fn applied_torque(&self) -> DVec3 {
        self.torque
    }

    /// Adds a raised patch. The plane stays at [`Self::ground`].
    pub fn add_bump(&mut self, bump: Bump) {
        self.bumps.push(bump);
    }

    /// Stops integration while still recording forces, for one-step force
    /// inspection. [`PhysicsWorld::step`] still clears the accumulators.
    pub fn set_frozen(&mut self, frozen: bool) {
        self.frozen = frozen;
    }
}

impl cogtopia_physics_api::ForceSink for FlatWorld {
    fn state(&self, body: BodyId) -> Option<BodyState> {
        if body == self.id {
            Some(self.state)
        } else {
            None
        }
    }

    fn apply_force(&mut self, body: BodyId, force: DVec3) {
        if body == self.id {
            self.force += force;
        }
    }

    fn apply_force_at(&mut self, body: BodyId, force: DVec3, point: DVec3) {
        if body != self.id {
            return;
        }
        self.force += force;
        self.torque += (point - self.state.translation).cross(force);
    }

    fn apply_torque(&mut self, body: BodyId, torque: DVec3) {
        if body == self.id {
            self.torque += torque;
        }
    }
}

impl PhysicsWorld for FlatWorld {
    fn step(&mut self, config: &StepConfig) {
        let dt = config.dt;
        if !self.frozen && dt.is_finite() && dt > 0.0 {
            let inverse_mass = 1.0 / self.state.mass.max(1e-9);
            let gravity = if config.gravity.is_finite() {
                config.gravity
            } else {
                DVec3::new(0.0, -cogtopia_physics_api::MC_GRAVITY, 0.0)
            };
            let acceleration = self.force * inverse_mass + gravity * self.desc.gravity_scale;
            self.state.linear_velocity += acceleration * dt;

            let omega = self.state.angular_velocity;
            let angular_acceleration = self
                .inverse_inertia
                .mul_vec3(self.torque - omega.cross(self.inertia.mul_vec3(omega)));
            self.state.angular_velocity += angular_acceleration * dt;

            self.state.translation += self.state.linear_velocity * dt;
            let delta = DQuat::from_scaled_axis(self.state.angular_velocity * dt);
            self.state.rotation = (delta * self.state.rotation).normalize();
            self.time += dt;
        }
        self.force = DVec3::ZERO;
        self.torque = DVec3::ZERO;
    }

    fn spawn(&mut self, desc: BodyDesc) -> Result<BodyId, PhysicsError> {
        let props = desc.mass_properties().ok_or(PhysicsError::MassRequired)?;
        let static_body = matches!(desc.kind, BodyKind::Static);
        self.state = BodyState {
            translation: desc.translation,
            rotation: desc.rotation,
            linear_velocity: desc.linear_velocity,
            angular_velocity: desc.angular_velocity,
            mass: props.mass,
            asleep: false,
        };
        self.desc = desc;
        self.inertia = props.inertia_about_com();
        self.inverse_inertia = self.inertia.inverse();
        self.frozen = static_body;
        Ok(self.id)
    }

    fn despawn(&mut self, body: BodyId) -> Option<BodySnapshot> {
        if body != self.id {
            return None;
        }
        Some(BodySnapshot {
            id: self.id,
            desc: self.desc.clone(),
            state: self.state,
        })
    }

    fn raycast(
        &self,
        origin: DVec3,
        direction: DVec3,
        max_distance: f64,
        _filter: RayFilter,
    ) -> Option<RayHit> {
        let dir = direction.normalize_or_zero();
        if !origin.is_finite()
            || !dir.is_finite()
            || dir == DVec3::ZERO
            || !max_distance.is_finite()
            || max_distance <= 0.0
        {
            return None;
        }

        let mut best = plane_hit(origin, dir, max_distance, self.ground, None);
        for bump in &self.bumps {
            let rect = (
                bump.centre_x - bump.half_x,
                bump.centre_x + bump.half_x,
                bump.centre_z - bump.half_z,
                bump.centre_z + bump.half_z,
            );
            if let Some(hit) = plane_hit(origin, dir, max_distance, bump.height, Some(rect))
                && best.is_none_or(|current| hit.distance < current.distance)
            {
                best = Some(hit);
            }
        }
        best
    }

    fn body_ids(&self) -> Vec<BodyId> {
        vec![self.id]
    }

    fn snapshot(&self) -> WorldSnapshot {
        WorldSnapshot {
            subworlds: Vec::new(),
            bodies: vec![BodySnapshot {
                id: self.id,
                desc: self.desc.clone(),
                state: self.state,
            }],
            time: self.time,
        }
    }

    fn restore(&mut self, snapshot: &WorldSnapshot) -> Result<(), PhysicsError> {
        let body = snapshot
            .bodies
            .iter()
            .find(|body| body.id == self.id)
            .ok_or_else(|| PhysicsError::InvalidSnapshot("missing body".to_owned()))?;
        self.desc = body.desc.clone();
        self.state = body.state;
        self.time = snapshot.time;
        self.force = DVec3::ZERO;
        self.torque = DVec3::ZERO;
        Ok(())
    }
}

/// Intersection with a horizontal plane, optionally bounded on X/Z.
fn plane_hit(
    origin: DVec3,
    dir: DVec3,
    max_distance: f64,
    height: f64,
    rect: Option<(f64, f64, f64, f64)>,
) -> Option<RayHit> {
    if dir.y >= -1e-9 {
        return None;
    }
    let distance = (height - origin.y) / dir.y;
    if !distance.is_finite() || distance < 0.0 || distance > max_distance {
        return None;
    }
    let point = origin + dir * distance;
    if let Some((min_x, max_x, min_z, max_z)) = rect
        && (point.x < min_x || point.x > max_x || point.z < min_z || point.z > max_z)
    {
        return None;
    }
    Some(RayHit {
        body: None,
        block: Some(IVec3::new(0, height.round() as i32, 0)),
        distance,
        point,
        normal: DVec3::Y,
    })
}
