//! Interactive 3D preview component.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use laser_city_shared::preview_mesh::{
    PreviewMeshError, PreviewMeshes, PreviewSheet, build_preview_meshes,
};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{HtmlCanvasElement, ResizeObserver};

use crate::map_request::{RequestGate, sleep};
use crate::model::PreviewState;
use crate::preview_renderer::{PreviewRenderer, SceneDimensions};

const PREVIEW_3D_DEBOUNCE_MS: i32 = 150;

type ResizeCallback = Closure<dyn FnMut(js_sys::Array, ResizeObserver)>;

struct ReadyMeshes {
    meshes: PreviewMeshes,
    dimensions: SceneDimensions,
}

#[derive(Clone)]
enum MeshState {
    Idle,
    Loading,
    Ready(Arc<ReadyMeshes>),
    Error(String),
}

#[derive(Default)]
struct RendererSlot {
    canvas: Option<HtmlCanvasElement>,
    renderer: Option<PreviewRenderer>,
    scene_id: usize,
    resize_observer: Option<ResizeObserver>,
    resize_callback: Option<ResizeCallback>,
}

impl Drop for RendererSlot {
    fn drop(&mut self) {
        if let Some(observer) = self.resize_observer.take() {
            observer.disconnect();
        }
        drop(self.resize_callback.take());
    }
}

struct Controller {
    preview: ReadSignal<PreviewState>,
    mesh_state: RwSignal<MeshState>,
    refreshing: RwSignal<bool>,
    renderer_error: RwSignal<Option<String>>,
    renderer_warning: RwSignal<Option<String>>,
    top_visible: RwSignal<bool>,
    backing_visible: RwSignal<bool>,
    explode_percent: RwSignal<f64>,
    mesh_gate: RequestGate,
    slot: RefCell<RendererSlot>,
}

impl Controller {
    fn new(preview: ReadSignal<PreviewState>) -> Self {
        Self {
            preview,
            mesh_state: RwSignal::new(MeshState::Idle),
            refreshing: RwSignal::new(false),
            renderer_error: RwSignal::new(None),
            renderer_warning: RwSignal::new(None),
            top_visible: RwSignal::new(true),
            backing_visible: RwSignal::new(true),
            explode_percent: RwSignal::new(0.0),
            mesh_gate: RequestGate::default(),
            slot: RefCell::new(RendererSlot::default()),
        }
    }

    fn schedule(self: &Rc<Self>, current: PreviewState) {
        let request_id = self.mesh_gate.next();
        let PreviewState::Ready(data) = current else {
            self.mesh_state.set(MeshState::Idle);
            self.refreshing.set(false);
            return;
        };
        let had_ready = matches!(self.mesh_state.get_untracked(), MeshState::Ready(_));
        if !had_ready {
            self.mesh_state.set(MeshState::Loading);
        }
        self.refreshing.set(had_ready);
        let controller = Rc::clone(self);
        spawn_local(async move {
            if let Err(error) = sleep(PREVIEW_3D_DEBOUNCE_MS).await {
                leptos::logging::error!("3D preview debounce failed: {error:?}");
                if controller.mesh_gate.is_current(request_id) {
                    controller.mesh_state.set(MeshState::Error(
                        "Die 3D-Vorschau konnte nicht aktualisiert werden. Bitte erneut versuchen."
                            .to_string(),
                    ));
                    controller.refreshing.set(false);
                }
                return;
            }
            if !controller.mesh_gate.is_current(request_id) {
                return;
            }
            let result = build_preview_meshes(
                &data.geometry,
                data.top_thickness_mm,
                data.backing_thickness_mm,
            );
            if !controller.mesh_gate.is_current(request_id) {
                return;
            }
            match result {
                Ok(meshes) => {
                    let dimensions = SceneDimensions::new(
                        data.width_mm,
                        data.height_mm,
                        data.top_thickness_mm,
                        data.backing_thickness_mm,
                    );
                    controller
                        .mesh_state
                        .set(MeshState::Ready(Arc::new(ReadyMeshes {
                            meshes,
                            dimensions,
                        })));
                }
                Err(error) => {
                    controller
                        .mesh_state
                        .set(MeshState::Error(mesh_error_message(&error)));
                }
            }
            controller.refreshing.set(false);
        });
    }

    fn render(&self) {
        let state = self.mesh_state.get_untracked();
        let top_visible = self.top_visible.get_untracked();
        let backing_visible = self.backing_visible.get_untracked();
        let explode_percent = self.explode_percent.get_untracked();
        match self.render_scene(&state, top_visible, backing_visible, explode_percent) {
            Ok(warning) => {
                self.renderer_error.set(None);
                self.renderer_warning.set(warning);
            }
            Err(message) => {
                self.renderer_error.set(Some(message));
                self.renderer_warning.set(None);
            }
        }
    }

    fn render_scene(
        &self,
        state: &MeshState,
        top_visible: bool,
        backing_visible: bool,
        explode_percent: f64,
    ) -> Result<Option<String>, String> {
        let mut slot = self.slot.borrow_mut();
        let Some(canvas) = slot.canvas.clone() else {
            return Ok(None);
        };
        let MeshState::Ready(data) = state else {
            slot.renderer = None;
            slot.scene_id = 0;
            return Ok(None);
        };
        let scene_id = Arc::as_ptr(data) as usize;
        if slot.renderer.is_none() {
            slot.renderer = Some(PreviewRenderer::new(
                &canvas,
                &data.meshes,
                data.dimensions,
            )?);
            slot.scene_id = scene_id;
        } else if slot.scene_id != scene_id {
            if let Some(renderer) = slot.renderer.as_mut() {
                renderer.set_meshes(&data.meshes, data.dimensions)?;
            }
            slot.scene_id = scene_id;
        }
        let renderer = slot
            .renderer
            .as_mut()
            .ok_or_else(|| "Der 3D-Renderer ist nicht verfügbar.".to_string())?;
        renderer.set_controls(top_visible, backing_visible, explode_percent);
        renderer.render()?;
        Ok(renderer.shadow_warning().map(str::to_string))
    }

    fn initialize(self: &Rc<Self>, canvas: HtmlCanvasElement) {
        slot_set_canvas(self, canvas.clone());
        let weak = Rc::downgrade(self);
        let callback =
            Closure::<dyn FnMut(js_sys::Array, ResizeObserver)>::new(move |_entries, _observer| {
                if let Some(controller) = weak.upgrade() {
                    controller.render();
                }
            });
        let observer = match ResizeObserver::new(callback.as_ref().unchecked_ref()) {
            Ok(observer) => observer,
            Err(error) => {
                leptos::logging::error!("3D resize observer failed: {error:?}");
                self.render();
                return;
            }
        };
        observer.observe(&canvas);
        let mut slot = self.slot.borrow_mut();
        slot.resize_observer = Some(observer);
        slot.resize_callback = Some(callback);
        drop(slot);
        self.render();
    }

    fn with_renderer(&self, action: impl FnOnce(&mut PreviewRenderer) -> Result<(), String>) {
        let result = {
            let mut slot = self.slot.borrow_mut();
            match slot.renderer.as_mut() {
                Some(renderer) => action(renderer),
                None => Ok(()),
            }
        };
        match result {
            Ok(()) => self.renderer_error.set(None),
            Err(message) => self.renderer_error.set(Some(message)),
        }
    }
}

fn slot_set_canvas(controller: &Controller, canvas: HtmlCanvasElement) {
    controller.slot.borrow_mut().canvas = Some(canvas);
}

#[derive(Clone, Copy)]
struct ViewSignals {
    mesh_state: RwSignal<MeshState>,
    refreshing: RwSignal<bool>,
    renderer_error: RwSignal<Option<String>>,
    renderer_warning: RwSignal<Option<String>>,
    top_visible: RwSignal<bool>,
    backing_visible: RwSignal<bool>,
    explode_percent: RwSignal<f64>,
}

impl ViewSignals {
    fn new(controller: &Controller) -> Self {
        Self {
            mesh_state: controller.mesh_state,
            refreshing: controller.refreshing,
            renderer_error: controller.renderer_error,
            renderer_warning: controller.renderer_warning,
            top_visible: controller.top_visible,
            backing_visible: controller.backing_visible,
            explode_percent: controller.explode_percent,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct DragState {
    button: Option<i16>,
    x: i32,
    y: i32,
    shift: bool,
}

#[component]
pub fn Preview3D(preview: ReadSignal<PreviewState>) -> impl IntoView {
    let controller = Rc::new(Controller::new(preview));
    let view_signals = ViewSignals::new(&controller);
    let canvas_ref = NodeRef::new();
    let drag = Rc::new(Cell::new(DragState::default()));

    let schedule_controller = Rc::clone(&controller);
    Effect::new(move |_| {
        let current = schedule_controller.preview.get();
        schedule_controller.schedule(current);
    });
    let render_controller = Rc::clone(&controller);
    Effect::new(move |_| {
        let _ = render_controller.mesh_state.get();
        let _ = render_controller.top_visible.get();
        let _ = render_controller.backing_visible.get();
        let _ = render_controller.explode_percent.get();
        render_controller.render();
    });
    let load_controller = Rc::clone(&controller);
    canvas_ref.on_load(move |canvas| load_controller.initialize(canvas));

    let down_drag = Rc::clone(&drag);
    let move_controller = Rc::clone(&controller);
    let move_drag = Rc::clone(&drag);
    let up_drag = Rc::clone(&drag);
    let leave_drag = Rc::clone(&drag);
    let wheel_controller = Rc::clone(&controller);
    let reset_controller = Rc::clone(&controller);
    let reset_drag = Rc::clone(&drag);

    view! {
        <div class="preview-3d">
            <div class="preview-3d-stage">
                <canvas
                    node_ref=canvas_ref
                    class="preview-3d-canvas"
                    tabindex="0"
                    aria-label="3D-Vorschau. Links ziehen zum Drehen, rechts oder mit Shift ziehen zum Verschieben, Mausrad zum Zoomen."
                    on:mousedown=move |event| {
                        let button = event.button();
                        if button != 0 && button != 2 {
                            return;
                        }
                        event.prevent_default();
                        down_drag.set(DragState {
                            button: Some(button),
                            x: event.client_x(),
                            y: event.client_y(),
                            shift: event.shift_key(),
                        });
                    }
                    on:mousemove=move |event| {
                        let current = move_drag.get();
                        let Some(button) = current.button else {
                            return;
                        };
                        let delta_x = (event.client_x() - current.x) as f32;
                        let delta_y = (event.client_y() - current.y) as f32;
                        move_drag.set(DragState {
                            x: event.client_x(),
                            y: event.client_y(),
                            ..current
                        });
                        if button == 0 && !current.shift {
                            move_controller.with_renderer(|renderer| {
                                renderer.rotate(delta_x, delta_y)
                            });
                        } else {
                            move_controller.with_renderer(|renderer| {
                                renderer.pan(delta_x, delta_y)
                            });
                        }
                    }
                    on:mouseup=move |_event| up_drag.set(DragState::default())
                    on:mouseleave=move |_event| leave_drag.set(DragState::default())
                    on:wheel=move |event| {
                        event.prevent_default();
                        wheel_controller.with_renderer(|renderer| {
                            renderer.zoom(event.delta_y() as f32)
                        });
                    }
                    on:contextmenu=move |event| event.prevent_default()
                ></canvas>
                {move || match view_signals.mesh_state.get() {
                    MeshState::Loading => Some(view! {
                        <div class="preview-overlay">
                            <span class="spinner"></span>
                            <p>{"3D-Vorschau wird erstellt …"}</p>
                        </div>
                    }.into_any()),
                    MeshState::Error(message) => Some(view! {
                        <div class="preview-overlay">
                            <p class="error" role="alert">{message}</p>
                        </div>
                    }.into_any()),
                    _ => None,
                }}
                {move || view_signals.renderer_error.get().map(|message| {
                    view! {
                        <div class="preview-overlay">
                            <p class="error" role="alert">{message}</p>
                        </div>
                    }.into_any()
                })}
                {move || view_signals.refreshing.get().then(|| {
                    view! {
                        <div class="preview-3d-refresh" role="status">
                            <span class="spinner"></span>
                            <span>{"Wird aktualisiert …"}</span>
                        </div>
                    }.into_any()
                })}
            </div>
            <div class="preview-3d-controls">
                <div class="preview-3d-layer-row">
                    <label class="check-row">
                        <input
                            type="checkbox"
                            prop:checked=move || view_signals.top_visible.get()
                            prop:disabled=move || !matches!(view_signals.mesh_state.get(), MeshState::Ready(_))
                            on:change=move |event| {
                                view_signals.top_visible.set(event_target_checked(&event));
                            }
                        />
                        <span>{"Oberseite"}</span>
                    </label>
                    <label class="check-row">
                        <input
                            type="checkbox"
                            prop:checked=move || view_signals.backing_visible.get()
                            prop:disabled=move || !matches!(view_signals.mesh_state.get(), MeshState::Ready(_))
                            on:change=move |event| {
                                view_signals.backing_visible.set(event_target_checked(&event));
                            }
                        />
                        <span>{"Rückseite"}</span>
                    </label>
                </div>
                <label class="preview-3d-explode">
                    <span>{"Auseinanderziehen"}</span>
                    <input
                        type="range"
                        min="0"
                        max="100"
                        step="1"
                        aria-label="Oberseite und Rückseite auseinanderziehen"
                        prop:value=move || view_signals.explode_percent.get().to_string()
                        prop:disabled=move || !matches!(view_signals.mesh_state.get(), MeshState::Ready(_))
                        on:input=move |event| {
                            if let Ok(value) = event_target_value(&event).parse::<f64>() {
                                view_signals.explode_percent.set(value);
                            }
                        }
                    />
                    <output>{move || format!("{} %", view_signals.explode_percent.get() as i32)}</output>
                </label>
                <button
                    type="button"
                    class="secondary"
                    prop:disabled=move || !matches!(view_signals.mesh_state.get(), MeshState::Ready(_))
                    on:click=move |_event| {
                        reset_drag.set(DragState::default());
                        reset_controller.with_renderer(|renderer| renderer.reset());
                    }
                >
                    {"Ansicht zentrieren"}
                </button>
            </div>
            <p class="hint">
                {"Schematische Materialvorschau · Links: drehen · Rechts/Shift: verschieben · Mausrad: zoomen"}
            </p>
            {move || view_signals.renderer_warning.get().map(|warning| {
                view! { <p class="warning" role="status">{warning}</p> }.into_any()
            })}
            {move || {
                (!view_signals.top_visible.get() && !view_signals.backing_visible.get()).then(|| {
                    view! { <p class="hint">{"Bitte mindestens ein Blatt aktivieren."}</p> }.into_any()
                })
            }}
        </div>
    }
}

fn mesh_error_message(error: &PreviewMeshError) -> String {
    match error {
        PreviewMeshError::InvalidThickness { sheet, .. } => format!(
            "Die Materialdicke der {} ist ungültig. Bitte ein anderes Material wählen.",
            sheet_label(*sheet)
        ),
        PreviewMeshError::InvalidGeometry(_) => concat!(
            "Die 3D-Geometrie konnte nicht erstellt werden. ",
            "Bitte andere Layer oder einen anderen Ausschnitt wählen."
        )
        .to_string(),
        PreviewMeshError::TriangulationFailed(sheet) => format!(
            "Die {} konnte nicht in Dreiecksflächen zerlegt werden. Bitte andere Layer oder einen anderen Ausschnitt wählen.",
            sheet_label(*sheet)
        ),
        PreviewMeshError::BudgetExceeded(_) => concat!(
            "Der Kartenausschnitt ist zu komplex für die 3D-Vorschau. ",
            "Bitte Layer reduzieren oder einen kleineren Ausschnitt wählen."
        )
        .to_string(),
    }
}

fn sheet_label(sheet: PreviewSheet) -> &'static str {
    match sheet {
        PreviewSheet::Top => "Oberseite",
        PreviewSheet::Backing => "Rückseite",
    }
}
