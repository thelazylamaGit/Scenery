//! The GPU pipelines: instanced shapes, and the composite of a Vello run's
//! scratch texture.

use vello::wgpu;

use crate::instance::Instance;
use crate::kind::{self, ShapeKind};

/// The texture format frames are drawn in. Vello writes only
/// `Rgba8Unorm`, and a non-sRGB format keeps blending in the encoded
/// space, as Vello blends.
pub const TARGET_FORMAT: wgpu::TextureFormat =
    wgpu::TextureFormat::Rgba8Unorm;

/// Blends premultiplied colour over what's there.
const PREMULTIPLIED_OVER: wgpu::BlendState =
    wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;

/// The instanced shape pipeline, and the uniform giving it the target size.
/// Its bind group also holds the frame's clip table, which grows, so the
/// renderer makes the group ([`ShapePipeline::group`]).
#[derive(Debug)]
pub(crate) struct ShapePipeline {
    pub pipeline: wgpu::RenderPipeline,
    pub frame: wgpu::Buffer,
    frame_layout: wgpu::BindGroupLayout,
}

impl ShapePipeline {
    pub fn new(
        device: &wgpu::Device,
        kinds: &[&ShapeKind],
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let module = device.create_shader_module(
            wgpu::ShaderModuleDescriptor {
                label: Some("scenery shapes"),
                source: wgpu::ShaderSource::Wgsl(
                    kind::shader(kinds).into(),
                ),
            },
        );
        let frame_layout = device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("scenery frame"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    // The clip table, read per pixel of a clipped shape.
                    table(1, wgpu::ShaderStages::FRAGMENT),
                    // Gradient records: the map into the gradient's space
                    // per vertex, the rest per pixel.
                    table(
                        2,
                        wgpu::ShaderStages::VERTEX
                            | wgpu::ShaderStages::FRAGMENT,
                    ),
                    // Gradient stops.
                    table(3, wgpu::ShaderStages::FRAGMENT),
                    // Shadow records: a shadow's reach per vertex, its
                    // corners and caster per pixel.
                    table(
                        4,
                        wgpu::ShaderStages::VERTEX
                            | wgpu::ShaderStages::FRAGMENT,
                    ),
                ],
            },
        );
        let frame = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenery frame"),
            // A `vec2<f32>`, padded to the 16 bytes a uniform needs.
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_pipeline_layout(
            &wgpu::PipelineLayoutDescriptor {
                label: Some("scenery shapes"),
                bind_group_layouts: &[Some(&frame_layout)],
                immediate_size: 0,
            },
        );
        // Matches `Instance`'s fields and the WGSL `Instance` locations.
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x2,
            2 => Float32x4,
            3 => Float32,
            4 => Float32,
            5 => Uint32,
            6 => Uint32,
            7 => Uint32,
        ];
        let pipeline = device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some("scenery shapes"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: Some(PREMULTIPLIED_OVER),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache,
            },
        );
        Self {
            pipeline,
            frame,
            frame_layout,
        }
    }

    /// The bind group for the target-size uniform and the frame's tables:
    /// clips, gradient records, gradient stops and shadow records.
    pub fn group(
        &self,
        device: &wgpu::Device,
        [clips, gradients, stops, shadows]: [&wgpu::Buffer; 4],
    ) -> wgpu::BindGroup {
        let buffers = [&self.frame, clips, gradients, stops, shadows];
        let entries: [_; 5] =
            std::array::from_fn(|binding| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: buffers[binding].as_entire_binding(),
            });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scenery frame"),
            layout: &self.frame_layout,
            entries: &entries,
        })
    }
}

/// A read-only storage buffer at `binding`, seen by `visibility`.
fn table(
    binding: u32,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Draws a scratch texture Vello rendered into over the target.
#[derive(Debug)]
pub(crate) struct CompositePipeline {
    pub pipeline: wgpu::RenderPipeline,
    pub layout: wgpu::BindGroupLayout,
}

impl CompositePipeline {
    pub fn new(
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let module = device.create_shader_module(
            wgpu::ShaderModuleDescriptor {
                label: Some("scenery composite"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("shaders/composite.wgsl").into(),
                ),
            },
        );
        let layout = device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("scenery scratch"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float {
                            filterable: false,
                        },
                        view_dimension:
                            wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            },
        );
        let pipeline_layout = device.create_pipeline_layout(
            &wgpu::PipelineLayoutDescriptor {
                label: Some("scenery composite"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            },
        );
        let pipeline = device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some("scenery composite"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: Some(PREMULTIPLIED_OVER),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache,
            },
        );
        Self { pipeline, layout }
    }
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    /// The vertex attributes read `Instance` at its fields' offsets.
    #[test]
    fn attributes_match_the_instance_layout() {
        assert_eq!(offset_of!(Instance, transform), 0);
        assert_eq!(offset_of!(Instance, geometry), 24);
        assert_eq!(offset_of!(Instance, radius), 40);
        assert_eq!(offset_of!(Instance, stroke_width), 44);
        assert_eq!(offset_of!(Instance, fill), 48);
        assert_eq!(offset_of!(Instance, stroke), 52);
        assert_eq!(offset_of!(Instance, shape), 56);
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x2,
            2 => Float32x4,
            3 => Float32,
            4 => Float32,
            5 => Uint32,
            6 => Uint32,
            7 => Uint32,
        ];
        let offsets: Vec<u64> = attributes
            .iter()
            .map(|attribute| attribute.offset)
            .collect();
        assert_eq!(offsets, [0, 16, 24, 40, 44, 48, 52, 56]);
    }
}
