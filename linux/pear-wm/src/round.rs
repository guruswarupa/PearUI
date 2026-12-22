//! Rounded bottom corners for windows. A window's own pixels are drawn with a small shader that fades the two
//! bottom corners out (the title bar draws its own rounded top corners), so they match the title bar.

use std::cell::RefCell;

use smithay::{
    backend::renderer::{
        Frame,
        element::{Element, Id, Kind, RenderElement, UnderlyingStorage, surface::WaylandSurfaceRenderElement},
        gles::{GlesError, GlesFrame, GlesRenderer, GlesTexProgram, Uniform, UniformName, UniformType},
        utils::CommitCounter,
    },
    utils::{Buffer as BufferCoords, Physical, Rectangle, Scale, Transform},
};

/// Smithay's default texture shader, plus a mask for the two bottom corners of the window.
/// `edges` is (left, right, bottom edge in framebuffer rows, direction from the bottom edge into the window: +1 or -1).
const SHADER: &str = r#"
#version 100
//_DEFINES_
#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif
precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif
uniform float alpha;
varying vec2 v_coords;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif
uniform vec4 edges;
uniform float radius;

void main() {
    vec4 color = texture2D(tex, v_coords);
#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0) * alpha;
#else
    color = color * alpha;
#endif
    if (radius > 0.0) {
        float up = (gl_FragCoord.y - edges.z) * edges.w;
        float from_left = gl_FragCoord.x - edges.x;
        float from_right = edges.y - gl_FragCoord.x;
        float cover = 1.0;
        if (up < radius) {
            if (from_left < radius) {
                float d = length(vec2(radius - from_left, radius - up)) - radius;
                cover = min(cover, clamp(0.5 - d, 0.0, 1.0));
            }
            if (from_right < radius) {
                float d = length(vec2(radius - from_right, radius - up)) - radius;
                cover = min(cover, clamp(0.5 - d, 0.0, 1.0));
            }
        }
        color = color * cover;
    }
#if defined(DEBUG_FLAGS)
    if (tint == 1.0) {
        color = vec4(0.0, 0.3, 0.0, 0.2) + color * 0.8;
    }
#endif
    gl_FragColor = color;
}
"#;

thread_local! {
    static PROGRAM: RefCell<Option<Option<GlesTexProgram>>> = const { RefCell::new(None) };
}

/// The shader, compiled the first time it is needed. None if the renderer refuses it (corners then stay square).
pub fn program(renderer: &mut GlesRenderer) -> Option<GlesTexProgram> {
    PROGRAM.with(|p| {
        p.borrow_mut()
            .get_or_insert_with(|| {
                let uniforms = [UniformName::new("edges", UniformType::_4f), UniformName::new("radius", UniformType::_1f)];
                match renderer.compile_custom_texture_shader(SHADER, &uniforms) {
                    Ok(program) => Some(program),
                    Err(e) => {
                        tracing::warn!("rounded corners are off: {e}");
                        None
                    }
                }
            })
            .clone()
    })
}

/// One surface of a window (the main one, or a child), drawn with its window's bottom corners rounded.
#[derive(Debug)]
pub struct RoundedSurface {
    inner: WaylandSurfaceRenderElement<GlesRenderer>,
    program: GlesTexProgram,
    /// The whole window (title bar included) on the screen.
    window: Rectangle<i32, Physical>,
    radius: f32,
}

impl RoundedSurface {
    pub fn new(inner: WaylandSurfaceRenderElement<GlesRenderer>, program: GlesTexProgram, window: Rectangle<i32, Physical>, radius: f32) -> Self {
        RoundedSurface { inner, program, window, radius }
    }
}

impl Element for RoundedSurface {
    fn id(&self) -> &Id {
        self.inner.id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }
    fn src(&self) -> Rectangle<f64, BufferCoords> {
        self.inner.src()
    }
    fn transform(&self) -> Transform {
        self.inner.transform()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }
    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }
    fn kind(&self) -> Kind {
        self.inner.kind()
    }
    // No opaque regions: the corners are see-through, so what is behind them has to be drawn too.
}

impl RenderElement<GlesRenderer> for RoundedSurface {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, BufferCoords>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&smithay::utils::user_data::UserDataMap>,
    ) -> Result<(), GlesError> {
        // gl_FragCoord counts rows from the bottom of the screen, and inside the window is upwards.
        let height = frame.output_size().h as f32;
        let bottom = (self.window.loc.y + self.window.size.h) as f32;
        let (row, toward_inside) = (height - bottom, 1.0);
        let edges = [self.window.loc.x as f32, (self.window.loc.x + self.window.size.w) as f32, row, toward_inside];
        frame.override_default_tex_program(self.program.clone(), vec![Uniform::new("edges", edges), Uniform::new("radius", self.radius)]);
        let result = self.inner.draw(frame, src, dst, damage, opaque_regions, cache);
        frame.clear_tex_program_override();
        result
    }

    fn underlying_storage(&self, renderer: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        self.inner.underlying_storage(renderer)
    }
}
