//! Draws every drone in one instanced draw call.
//!
//! A dart is a small triangle with a position, a heading and a colour. The
//! shell collects one per drone each frame, uploads them as a single buffer,
//! and the vertex shader builds the three corners. The GPU work is the same
//! for a hundred darts or a hundred thousand: one upload, one draw.
//!
//! It plugs into egui's own render pass as a paint callback, so the darts are
//! layered with everything else egui draws.

use eframe::egui_wgpu::{self, wgpu};

/// One drone, as the GPU sees it. World coordinates; `dir` is a unit vector.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Dart {
    pub pos: [f32; 2],
    pub dir: [f32; 2],
    /// Gamma-space RGBA, matching the surface egui renders to.
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct View {
    /// World to clip space: `clip = world * xform.xy + xform.zw`.
    xform: [f32; 4],
    /// `x` is the dart size multiplier; the rest is padding.
    misc: [f32; 4],
}

const SHADER: &str = r"
struct View { xform: vec4f, misc: vec4f }
@group(0) @binding(0) var<uniform> view: View;

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn vs(
    @builtin(vertex_index) corner: u32,
    @location(0) pos: vec2f,
    @location(1) dir: vec2f,
    @location(2) color: vec4f,
) -> Out {
    // Nose, then the two tail corners, in the dart's own frame.
    var shape = array<vec2f, 3>(vec2f(5.0, 0.0), vec2f(-3.0, 2.6), vec2f(-3.0, -2.6));
    let local = shape[corner] * view.misc.x;
    let world = pos + dir * local.x + vec2f(-dir.y, dir.x) * local.y;
    var out: Out;
    out.pos = vec4f(world * view.xform.xy + view.xform.zw, 0.0, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    return in.color;
}
";

/// GPU resources, created once and kept in egui's callback resources.
struct DartRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    view: wgpu::Buffer,
    instances: wgpu::Buffer,
    capacity: usize,
}

fn instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ksim darts"),
        size: (capacity * std::mem::size_of::<Dart>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl DartRenderer {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ksim darts"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let view = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ksim view"),
            size: std::mem::size_of::<View>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ksim view"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ksim view"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: view.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ksim darts"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ksim darts"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Dart>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                })],
            },
            // No culling: flipping y for the screen reverses the winding.
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let capacity = 4096;
        DartRenderer {
            pipeline,
            bind_group,
            view,
            instances: instance_buffer(device, capacity),
            capacity,
        }
    }
}

/// Create the dart pipeline. Call once, when the window is created.
pub fn install(render_state: &egui_wgpu::RenderState) {
    let renderer = DartRenderer::new(&render_state.device, render_state.target_format);
    render_state
        .renderer
        .write()
        .callback_resources
        .insert(renderer);
}

/// One frame's darts, handed to egui as a paint callback.
pub struct DartCallback {
    pub darts: Vec<Dart>,
    /// World to clip space within the callback's rectangle; see [`View`].
    pub xform: [f32; 4],
    pub size: f32,
}

impl egui_wgpu::CallbackTrait for DartCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(renderer) = resources.get_mut::<DartRenderer>() else {
            return Vec::new();
        };
        if self.darts.len() > renderer.capacity {
            renderer.capacity = self.darts.len().next_power_of_two();
            renderer.instances = instance_buffer(device, renderer.capacity);
        }
        queue.write_buffer(&renderer.instances, 0, bytemuck::cast_slice(&self.darts));
        let view = View {
            xform: self.xform,
            misc: [self.size, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&renderer.view, 0, bytemuck::bytes_of(&view));
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(renderer) = resources.get::<DartRenderer>() else {
            return;
        };
        if self.darts.is_empty() {
            return;
        }
        pass.set_pipeline(&renderer.pipeline);
        pass.set_bind_group(0, &renderer.bind_group, &[]);
        pass.set_vertex_buffer(0, renderer.instances.slice(..));
        pass.draw(0..3, 0..self.darts.len() as u32);
    }
}
