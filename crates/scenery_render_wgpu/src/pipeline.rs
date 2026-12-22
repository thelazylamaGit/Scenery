//! The instanced shape pipeline.

use crate::instance::Instance;
use crate::kind::{self, ShapeKind};

/// The texture format frames are drawn in. A non-sRGB format keeps
/// blending in the encoded space, as Vello blends.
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
        let entries = [
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                // The size per vertex, the text correction per pixel.
                visibility: wgpu::ShaderStages::VERTEX
                    | wgpu::ShaderStages::FRAGMENT,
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
            // The atlas's mask page, read exactly per pixel.
            #[cfg(feature = "text-atlas")]
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float {
                        filterable: false,
                    },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ];
        let frame_layout = device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("scenery frame"),
                entries: &entries,
            },
        );
        let frame = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenery frame"),
            // Two `vec2<f32>`: the size, and the text correction.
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
            2 => Float32x2,
            3 => Float32x4,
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

    /// The bind group for the frame uniform and the frame's tables:
    /// clips, gradient records, gradient stops and shadow records; and
    /// the atlas texture.
    pub fn group(
        &self,
        device: &wgpu::Device,
        [clips, gradients, stops, shadows]: [&wgpu::Buffer; 4],
        #[cfg(feature = "text-atlas")] atlas: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let buffers = [&self.frame, clips, gradients, stops, shadows];
        let entries: [_; 5] =
            std::array::from_fn(|binding| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: buffers[binding].as_entire_binding(),
            });
        #[cfg(feature = "text-atlas")]
        let entries = {
            let [a, b, c, d, e] = entries;
            [
                a,
                b,
                c,
                d,
                e,
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(
                        atlas,
                    ),
                },
            ]
        };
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

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    /// The vertex attributes read `Instance` at its fields' offsets.
    #[test]
    fn attributes_match_the_instance_layout() {
        assert_eq!(offset_of!(Instance, transform), 0);
        assert_eq!(offset_of!(Instance, half), 24);
        assert_eq!(offset_of!(Instance, radii), 32);
        assert_eq!(offset_of!(Instance, stroke_width), 48);
        assert_eq!(offset_of!(Instance, fill), 52);
        assert_eq!(offset_of!(Instance, stroke), 56);
        assert_eq!(offset_of!(Instance, shape), 60);
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x2,
            2 => Float32x2,
            3 => Float32x4,
            4 => Float32,
            5 => Uint32,
            6 => Uint32,
            7 => Uint32,
        ];
        let offsets: Vec<u64> = attributes
            .iter()
            .map(|attribute| attribute.offset)
            .collect();
        assert_eq!(offsets, [0, 16, 24, 32, 48, 52, 56, 60]);
    }
}
