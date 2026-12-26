//! WebGL2 renderer for the schematic physical preview.

use std::sync::Arc;

use laser_city_shared::preview_mesh::{PreviewMesh, PreviewMeshes};
use three_d::{
    AmbientLight, Camera, ClearState, CpuMesh, DirectionalLight, Gm, Indices, Mat4, Mesh,
    MetricSpace, PhysicalMaterial, Positions, RenderTarget, Srgba, Vec3, Viewport, degrees, vec3,
};
use wasm_bindgen::JsCast;
use web_sys::HtmlCanvasElement;

const SHADOW_MAP_SIZE: u32 = 1024;
const SHADOW_UNAVAILABLE_WARNING: &str =
    "Schatten sind in diesem Browser nicht verfügbar. Die 3D-Geometrie wird trotzdem angezeigt.";

type Sheet = Gm<Mesh, PhysicalMaterial>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneDimensions {
    width_mm: f32,
    depth_mm: f32,
    top_thickness_mm: f32,
    backing_thickness_mm: f32,
}

impl SceneDimensions {
    pub fn new(
        width_mm: f64,
        depth_mm: f64,
        top_thickness_mm: f64,
        backing_thickness_mm: f64,
    ) -> Self {
        Self {
            width_mm: width_mm as f32,
            depth_mm: depth_mm as f32,
            top_thickness_mm: top_thickness_mm as f32,
            backing_thickness_mm: backing_thickness_mm as f32,
        }
    }

    fn total_thickness_mm(self) -> f32 {
        self.top_thickness_mm + self.backing_thickness_mm
    }

    fn max_extent_mm(self) -> f32 {
        self.width_mm
            .max(self.depth_mm)
            .max(self.total_thickness_mm())
            .max(1.0)
    }
}

#[derive(Clone, Copy)]
struct CameraHome {
    position: Vec3,
    target: Vec3,
    up: Vec3,
    z_near: f32,
    z_far: f32,
    min_distance: f32,
    max_distance: f32,
}

impl CameraHome {
    fn new(dimensions: SceneDimensions) -> Self {
        let extent = dimensions.max_extent_mm();
        let target = vec3(0.0, dimensions.total_thickness_mm() * 0.5, 0.0);
        let distance = extent * 1.6;
        Self {
            position: target + vec3(extent * 1.2, extent * 0.9, extent * 1.2),
            target,
            up: vec3(0.0, 1.0, 0.0),
            z_near: (distance / 1000.0).max(0.01),
            z_far: distance * 20.0,
            min_distance: extent * 0.35,
            max_distance: extent * 8.0,
        }
    }

    fn camera(self, width: u32, height: u32, explode_offset: f32) -> Camera {
        let shift = vec3(0.0, explode_offset * 0.5, 0.0);
        Camera::new_perspective(
            Viewport::new_at_origo(width, height),
            self.position + shift,
            self.target + shift,
            self.up,
            degrees(45.0),
            self.z_near,
            self.z_far,
        )
    }
}

pub struct PreviewRenderer {
    canvas: HtmlCanvasElement,
    context: three_d::Context,
    camera: Camera,
    home: CameraHome,
    orbit_target: Vec3,
    viewport_width: u32,
    viewport_height: u32,
    dimensions: SceneDimensions,
    top: Option<Sheet>,
    backing: Option<Sheet>,
    top_visible: bool,
    backing_visible: bool,
    explode_offset: f32,
    ambient: AmbientLight,
    directional: DirectionalLight,
    shadows_supported: bool,
    shadow_warning: Option<&'static str>,
}

impl PreviewRenderer {
    pub fn new(
        canvas: &HtmlCanvasElement,
        meshes: &PreviewMeshes,
        dimensions: SceneDimensions,
    ) -> Result<Self, String> {
        let (viewport_width, viewport_height) = drawing_buffer_size(canvas);
        canvas.set_width(viewport_width);
        canvas.set_height(viewport_height);
        let (context, shadows_supported) = create_context(canvas)?;
        let home = CameraHome::new(dimensions);
        let camera = home.camera(viewport_width, viewport_height, 0.0);
        let shadow_warning = if shadows_supported {
            None
        } else {
            Some(SHADOW_UNAVAILABLE_WARNING)
        };
        let mut renderer = Self {
            canvas: canvas.clone(),
            context: context.clone(),
            camera,
            home,
            orbit_target: home.target,
            viewport_width,
            viewport_height,
            dimensions,
            top: None,
            backing: None,
            top_visible: true,
            backing_visible: true,
            explode_offset: 0.0,
            ambient: AmbientLight::new(&context, 0.45, Srgba::WHITE),
            directional: DirectionalLight::new(&context, 1.1, Srgba::WHITE, vec3(-0.8, -1.0, -0.6)),
            shadows_supported,
            shadow_warning,
        };
        renderer.set_meshes(meshes, dimensions)?;
        renderer.set_controls(true, true, 0.0);
        Ok(renderer)
    }

    pub fn set_meshes(
        &mut self,
        meshes: &PreviewMeshes,
        dimensions: SceneDimensions,
    ) -> Result<(), String> {
        self.top = build_sheet(&self.context, &meshes.top, Srgba::new_opaque(58, 58, 62));
        self.backing = build_sheet(
            &self.context,
            &meshes.backing,
            Srgba::new_opaque(184, 151, 107),
        );
        if self.dimensions != dimensions {
            self.dimensions = dimensions;
            self.home = CameraHome::new(dimensions);
            self.explode_offset = 0.0;
            self.reset_camera();
        }
        Ok(())
    }

    pub fn set_controls(&mut self, top_visible: bool, backing_visible: bool, explode_percent: f64) {
        self.top_visible = top_visible;
        self.backing_visible = backing_visible;
        let new_offset = self.dimensions.max_extent_mm()
            * 0.35
            * (explode_percent.clamp(0.0, 100.0) / 100.0) as f32;
        let delta = new_offset - self.explode_offset;
        if delta.abs() > f32::EPSILON {
            let shift = vec3(0.0, delta * 0.5, 0.0);
            self.camera.translate(shift);
            self.orbit_target += shift;
            self.explode_offset = new_offset;
        }
        if let Some(top) = &mut self.top {
            top.set_transformation(Mat4::from_translation(vec3(0.0, self.explode_offset, 0.0)));
        }
    }

    pub fn render(&mut self) -> Result<(), String> {
        self.update_viewport();
        let sheets = visible_sheets(
            &self.top,
            &self.backing,
            self.top_visible,
            self.backing_visible,
        );
        if self.shadows_supported {
            if sheets.is_empty() {
                self.directional.clear_shadow_map();
            } else {
                match self
                    .directional
                    .generate_shadow_map(SHADOW_MAP_SIZE, sheets.clone())
                {
                    Ok(()) => self.shadow_warning = None,
                    Err(error) => {
                        leptos::logging::error!("3D shadow map failed: {error:?}");
                        self.directional.clear_shadow_map();
                        self.shadow_warning = Some(SHADOW_UNAVAILABLE_WARNING);
                    }
                }
            }
        }
        let objects = sheets
            .into_iter()
            .map(|sheet| sheet as &dyn three_d::Object)
            .collect::<Vec<_>>();
        let lights: [&dyn three_d::Light; 2] = [&self.ambient, &self.directional];
        RenderTarget::screen(&self.context, self.viewport_width, self.viewport_height)
            .clear(ClearState::color_and_depth(0.88, 0.88, 0.9, 1.0, 1.0))
            .render(&self.camera, objects, &lights);
        self.context.error_check().map_err(|error| {
            leptos::logging::error!("3D render failed: {error:?}");
            "Die 3D-Ansicht konnte nicht gezeichnet werden. Bitte 2D verwenden oder die Ansicht neu laden."
                .to_string()
        })
    }

    pub fn rotate(&mut self, delta_x: f32, delta_y: f32) -> Result<(), String> {
        self.camera
            .rotate_around_with_fixed_up(self.orbit_target, delta_x * 0.01, delta_y * 0.01);
        self.render()
    }

    pub fn pan(&mut self, delta_x: f32, delta_y: f32) -> Result<(), String> {
        let distance = self.camera.position().distance(self.camera.target());
        let scale = (distance * 0.0015).max(0.001);
        let change = self.camera.right_direction() * (-delta_x * scale)
            + self.camera.up_orthogonal() * (delta_y * scale);
        self.camera.translate(change);
        self.orbit_target += change;
        self.render()
    }

    pub fn zoom(&mut self, delta_y: f32) -> Result<(), String> {
        let distance = self.camera.position().distance(self.orbit_target);
        let delta = -delta_y * distance * 0.001;
        self.camera.zoom_towards(
            self.orbit_target,
            delta,
            self.home.min_distance,
            self.home.max_distance,
        );
        self.render()
    }

    pub fn reset(&mut self) -> Result<(), String> {
        self.reset_camera();
        self.render()
    }

    pub fn shadow_warning(&self) -> Option<&'static str> {
        self.shadow_warning
    }

    fn reset_camera(&mut self) {
        self.camera = self.home.camera(
            self.viewport_width,
            self.viewport_height,
            self.explode_offset,
        );
        self.orbit_target = self.camera.target();
    }

    fn update_viewport(&mut self) {
        let (width, height) = drawing_buffer_size(&self.canvas);
        if width == self.viewport_width && height == self.viewport_height {
            return;
        }
        self.canvas.set_width(width);
        self.canvas.set_height(height);
        self.viewport_width = width;
        self.viewport_height = height;
        let _ = self
            .camera
            .set_viewport(Viewport::new_at_origo(width, height));
    }
}

// three-d requires an Arc; the WebGL context remains on the single wasm thread.
#[allow(clippy::arc_with_non_send_sync)]
fn create_context(canvas: &HtmlCanvasElement) -> Result<(three_d::Context, bool), String> {
    let webgl2 = canvas
        .get_context("webgl2")
        .map_err(|error| {
            leptos::logging::error!("WebGL2 context request failed: {error:?}");
            "WebGL2 konnte nicht gestartet werden. Bitte 2D verwenden oder WebGL2 aktivieren."
                .to_string()
        })?
        .ok_or_else(|| {
            "WebGL2 ist in diesem Browser nicht verfügbar. Bitte 2D verwenden oder WebGL2 aktivieren."
                .to_string()
        })?
        .dyn_into::<web_sys::WebGl2RenderingContext>()
        .map_err(|error| {
            leptos::logging::error!("WebGL2 context cast failed: {error:?}");
            "WebGL2-Kontext ist ungültig. Bitte 2D verwenden oder die Ansicht neu laden."
                .to_string()
        })?;
    let shadows_supported = [
        "EXT_color_buffer_float",
        "OES_texture_float_linear",
        "OES_texture_half_float_linear",
    ]
    .iter()
    .all(|extension| webgl2.get_extension(extension).ok().flatten().is_some());
    let gl = three_d::context::Context::from_webgl2_context(webgl2);
    let context = three_d::Context::from_gl_context(Arc::new(gl)).map_err(|error| {
        leptos::logging::error!("3D context creation failed: {error:?}");
        "Der 3D-Kontext konnte nicht erstellt werden. Bitte 2D verwenden oder die Ansicht neu laden."
            .to_string()
    })?;
    Ok((context, shadows_supported))
}

fn drawing_buffer_size(canvas: &HtmlCanvasElement) -> (u32, u32) {
    let pixel_ratio = web_sys::window()
        .map(|window| window.device_pixel_ratio())
        .unwrap_or(1.0)
        .clamp(1.0, 2.0);
    let css_width = canvas.client_width();
    let css_height = canvas.client_height();
    let width = if css_width > 0 { css_width as u32 } else { 800 };
    let height = if css_height > 0 {
        css_height as u32
    } else {
        600
    };
    (
        ((width as f64 * pixel_ratio).round() as u32).max(1),
        ((height as f64 * pixel_ratio).round() as u32).max(1),
    )
}

fn build_sheet(context: &three_d::Context, mesh: &PreviewMesh, color: Srgba) -> Option<Sheet> {
    if mesh.positions.is_empty() || mesh.indices.is_empty() {
        return None;
    }
    let cpu_mesh = CpuMesh {
        positions: Positions::F32(
            mesh.positions
                .iter()
                .map(|position| vec3(position[0], position[1], position[2]))
                .collect(),
        ),
        normals: Some(
            mesh.normals
                .iter()
                .map(|normal| vec3(normal[0], normal[1], normal[2]))
                .collect(),
        ),
        indices: Indices::U32(mesh.indices.clone()),
        ..Default::default()
    };
    let mesh = Mesh::new(context, &cpu_mesh);
    let material = PhysicalMaterial {
        albedo: color,
        metallic: 0.0,
        roughness: 0.85,
        ..Default::default()
    };
    Some(Gm::new(mesh, material))
}

fn visible_sheets<'a>(
    top: &'a Option<Sheet>,
    backing: &'a Option<Sheet>,
    top_visible: bool,
    backing_visible: bool,
) -> Vec<&'a Sheet> {
    let mut sheets = Vec::with_capacity(2);
    if top_visible && let Some(top) = top {
        sheets.push(top);
    }
    if backing_visible && let Some(backing) = backing {
        sheets.push(backing);
    }
    sheets
}
