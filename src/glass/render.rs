//! Draws the backdrop and the glass over it with OpenGL.
//!
//! The backdrop and its Gaussian blur are cached in textures. A frame that only
//! moves panels, such as scrolling, redraws one quad per panel.
use super::{Glass, Look, Shape};
use glow::HasContext;
use gtk::{gdk, prelude::*};
use std::rc::Rc;

const VERTEX: &str = "
uniform vec4 quad;
void main() {
    vec2 p = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    gl_Position = vec4(quad.xy + p * quad.zw, 0., 1.);
}";
/// The blur runs on a smaller copy. It hides the difference and costs far less.
const REDUCE: i32 = 4;

type Error = String;
struct Target {
    texture: glow::Texture,
    buffer: glow::Framebuffer,
    width: i32,
    height: i32,
}
#[derive(Clone, PartialEq)]
struct Painted {
    width: i32,
    height: i32,
    scale: f32,
    look: Look,
    style: i32,
    blur: f32,
    picture: u64,
}
pub struct Renderer {
    gl: Rc<glow::Context>,
    array: glow::VertexArray,
    scene: glow::Program,
    blur: glow::Program,
    copy: glow::Program,
    lens: glow::Program,
    sharp: Option<Target>,
    soft: Option<[Target; 2]>,
    painted: Option<Painted>,
    picture: Option<(u64, glow::Texture, f32)>,
}

fn library() -> Result<(), Error> {
    use std::sync::OnceLock;
    static LOADED: OnceLock<Result<(), Error>> = OnceLock::new();
    LOADED
        .get_or_init(|| {
            // SAFETY: GTK already links this library, so its initialisers have run.
            let library = unsafe { libloading::os::unix::Library::new("libepoxy.so.0") }
                .map_err(|e| e.to_string())?;
            epoxy::load_with(|name| {
                // SAFETY: only the address is taken here.
                unsafe { library.get::<*const std::ffi::c_void>(name.as_bytes()) }
                    .map_or(std::ptr::null(), |symbol| *symbol)
            });
            std::mem::forget(library);
            Ok(())
        })
        .clone()
}

impl Renderer {
    /// The caller has made the area's context current.
    pub fn new(context: &gdk::GLContext) -> Result<Self, Error> {
        library()?;
        let es = context.api() == gdk::GLAPI::GLES;
        let header = if es {
            "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        } else {
            "#version 150\n"
        };
        // SAFETY: the context is current, and every object belongs to it.
        unsafe {
            let gl = glow::Context::from_loader_function(epoxy::get_proc_addr);
            let program = |fragment: &str| -> Result<glow::Program, Error> {
                let program = gl.create_program()?;
                for (kind, body) in [
                    (glow::VERTEX_SHADER, VERTEX),
                    (glow::FRAGMENT_SHADER, fragment),
                ] {
                    let shader = gl.create_shader(kind)?;
                    gl.shader_source(shader, &format!("{header}{body}"));
                    gl.compile_shader(shader);
                    if !gl.get_shader_compile_status(shader) {
                        return Err(gl.get_shader_info_log(shader));
                    }
                    gl.attach_shader(program, shader);
                    gl.delete_shader(shader);
                }
                gl.link_program(program);
                if !gl.get_program_link_status(program) {
                    return Err(gl.get_program_info_log(program));
                }
                Ok(program)
            };
            Ok(Self {
                scene: program(include_str!("scene.frag"))?,
                blur: program(include_str!("blur.frag"))?,
                copy: program(include_str!("copy.frag"))?,
                lens: program(include_str!("lens.frag"))?,
                array: gl.create_vertex_array()?,
                gl: Rc::new(gl),
                sharp: None,
                soft: None,
                painted: None,
                picture: None,
            })
        }
    }

    unsafe fn target(&self, width: i32, height: i32, mipmap: bool) -> Result<Target, Error> {
        let gl = &self.gl;
        unsafe {
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                width,
                height,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            self.filter(mipmap);
            let buffer = gl
                .create_framebuffer()
                .inspect_err(|_| gl.delete_texture(texture))?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(buffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                gl.delete_framebuffer(buffer);
                gl.delete_texture(texture);
                return Err("Incomplete glass framebuffer".into());
            }
            Ok(Target {
                texture,
                buffer,
                width,
                height,
            })
        }
    }
    unsafe fn filter(&self, mipmap: bool) {
        let min = if mipmap {
            glow::LINEAR_MIPMAP_LINEAR
        } else {
            glow::LINEAR
        };
        for (key, value) in [
            (glow::TEXTURE_MIN_FILTER, min),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            unsafe {
                self.gl
                    .tex_parameter_i32(glow::TEXTURE_2D, key, value as i32)
            }
        }
    }
    unsafe fn discard(&self, target: &Target) {
        unsafe {
            self.gl.delete_framebuffer(target.buffer);
            self.gl.delete_texture(target.texture);
        }
    }
    unsafe fn float(&self, program: glow::Program, name: &str, v: &[f32]) {
        let gl = &self.gl;
        unsafe {
            let at = gl.get_uniform_location(program, name);
            match *v {
                [a] => gl.uniform_1_f32(at.as_ref(), a),
                [a, b] => gl.uniform_2_f32(at.as_ref(), a, b),
                [a, b, c] => gl.uniform_3_f32(at.as_ref(), a, b, c),
                [a, b, c, d] => gl.uniform_4_f32(at.as_ref(), a, b, c, d),
                _ => unreachable!(),
            }
        }
    }
    unsafe fn sampler(
        &self,
        program: glow::Program,
        name: &str,
        unit: u32,
        texture: Option<glow::Texture>,
    ) {
        let gl = &self.gl;
        unsafe {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, texture);
            let at = gl.get_uniform_location(program, name);
            gl.uniform_1_i32(at.as_ref(), unit as i32);
        }
    }
    unsafe fn fill(&self, program: glow::Program) {
        unsafe {
            self.float(program, "quad", &[-1., -1., 2., 2.]);
            self.gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }

    unsafe fn load_picture(&mut self, glass: &Glass) -> Result<(), Error> {
        let Some((id, texture)) = &glass.picture else {
            return Ok(());
        };
        if self.picture.as_ref().is_some_and(|(old, ..)| old == id) {
            return Ok(());
        }
        let (w, h) = (texture.width(), texture.height());
        let mut downloader = gdk::TextureDownloader::new(texture);
        downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
        let (bytes, stride) = downloader.download_bytes();
        let gl = &self.gl;
        unsafe {
            if let Some((_, old, _)) = self.picture.take() {
                gl.delete_texture(old);
            }
            let handle = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(handle));
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, (stride / 4) as i32);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&bytes)),
            );
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.generate_mipmap(glow::TEXTURE_2D);
            self.filter(true);
            self.picture = Some((*id, handle, w as f32 / h as f32));
        }
        Ok(())
    }

    unsafe fn paint_backdrop(&mut self, want: Painted) -> Result<(), Error> {
        let (w, h) = (want.width, want.height);
        unsafe {
            if self
                .sharp
                .as_ref()
                .is_none_or(|t| (t.width, t.height) != (w, h))
            {
                // Commit the three targets together so a failed resize is safe to retry.
                let (sw, sh) = ((w / REDUCE).max(1), (h / REDUCE).max(1));
                let sharp = self.target(w, h, true)?;
                let across = self
                    .target(sw, sh, false)
                    .inspect_err(|_| self.discard(&sharp))?;
                let down = self.target(sw, sh, false).inspect_err(|_| {
                    self.discard(&sharp);
                    self.discard(&across);
                })?;
                if let Some(old) = self.sharp.replace(sharp) {
                    self.discard(&old);
                }
                for old in self.soft.replace([across, down]).into_iter().flatten() {
                    self.discard(&old);
                }
            }
            let gl = self.gl.clone();
            let sharp = self.sharp.as_ref().unwrap();
            let [across, down] = self.soft.as_ref().unwrap();
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);

            gl.use_program(Some(self.scene));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(sharp.buffer));
            gl.viewport(0, 0, w, h);
            self.float(self.scene, "size", &[w as f32, h as f32]);
            for (name, value) in ["warm", "sky", "vivid", "deep"]
                .into_iter()
                .zip(want.look.palette)
            {
                self.float(self.scene, name, &value);
            }
            self.float(self.scene, "dark", &[want.look.dark]);
            let picture = self.picture.as_ref().map(|p| p.1);
            self.float(
                self.scene,
                "aspect",
                &[self.picture.as_ref().map_or(1., |p| p.2)],
            );
            self.sampler(self.scene, "picture", 0, picture);
            let style = if want.style == 3 && picture.is_none() {
                0
            } else {
                want.style
            };
            let at = gl.get_uniform_location(self.scene, "style");
            gl.uniform_1_i32(at.as_ref(), style);
            self.fill(self.scene);
            gl.bind_texture(glow::TEXTURE_2D, Some(sharp.texture));
            gl.generate_mipmap(glow::TEXTURE_2D);

            gl.use_program(Some(self.blur));
            let size = [across.width as f32, across.height as f32];
            gl.viewport(0, 0, across.width, across.height);
            self.float(self.blur, "size", &size);
            let sigma = want.blur * want.scale / REDUCE as f32;
            self.float(self.blur, "sigma", &[sigma.max(0.05)]);
            for (from, to, stride, level) in [
                (sharp, across, [1. / size[0], 0.], 2.),
                (across, down, [0., 1. / size[1]], 0.),
            ] {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(to.buffer));
                self.sampler(self.blur, "source", 0, Some(from.texture));
                self.float(self.blur, "stride", &stride);
                self.float(self.blur, "level", &[level]);
                self.fill(self.blur);
            }
        }
        self.painted = Some(want);
        Ok(())
    }

    /// Paints a frame. `attach` binds the area's own framebuffer again.
    pub fn draw(
        &mut self,
        (width, height, scale): (i32, i32, f32),
        look: &Look,
        glass: &Glass,
        shapes: &[Shape],
        attach: impl Fn(),
    ) -> Result<(), Error> {
        let (w, h) = (
            ((width as f32 * scale).round() as i32).max(1),
            ((height as f32 * scale).round() as i32).max(1),
        );
        let want = Painted {
            width: w,
            height: h,
            scale,
            look: look.clone(),
            style: glass.backdrop as i32,
            blur: glass.blur,
            picture: glass.picture.as_ref().map_or(0, |p| p.0),
        };
        // SAFETY: GTK made the context current before emitting `render`.
        unsafe {
            let gl = self.gl.clone();
            gl.bind_vertex_array(Some(self.array));
            if self.painted.as_ref() != Some(&want) {
                self.load_picture(glass)?;
                self.paint_backdrop(want)?;
            }
            attach();
            gl.viewport(0, 0, w, h);
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::DEPTH_TEST);
            let sharp = self.sharp.as_ref().unwrap().texture;
            let soft = self.soft.as_ref().unwrap()[1].texture;
            gl.use_program(Some(self.copy));
            self.sampler(self.copy, "source", 0, Some(sharp));
            self.float(self.copy, "size", &[w as f32, h as f32]);
            self.fill(self.copy);

            let p = self.lens;
            gl.use_program(Some(p));
            self.sampler(p, "sharp", 0, Some(sharp));
            self.sampler(p, "soft", 1, Some(soft));
            self.float(p, "size", &[width as f32, height as f32]);
            for (name, value) in [
                ("scale", scale),
                ("saturation", glass.saturation),
                ("refraction", glass.refraction),
                ("specular", glass.specular),
                ("dark", look.dark),
            ] {
                self.float(p, name, &[value]);
            }
            self.float(p, "body", &look.body);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.enable(glow::SCISSOR_TEST);
            for s in shapes {
                let clip = s.clip.map(|v| (v * scale).round() as i32);
                gl.scissor(
                    clip[0],
                    h - clip[1] - clip[3],
                    clip[2].max(0),
                    clip[3].max(0),
                );
                let spread = 40.;
                let [x, y, sw, sh] = s.rect;
                let (px, py) = (2. / width as f32, 2. / height as f32);
                self.float(
                    p,
                    "quad",
                    &[
                        (x - spread) * px - 1.,
                        1. - (y + sh + spread) * py,
                        (sw + 2. * spread) * px,
                        (sh + 2. * spread) * py,
                    ],
                );
                self.float(p, "shape", &[x + sw / 2., y + sh / 2., sw / 2., sh / 2.]);
                self.float(p, "radius", &[s.radius.min(sw / 2.).min(sh / 2.)]);
                self.float(p, "tint", &[(glass.tint * s.weight).clamp(0., 1.)]);
                self.float(p, "shade", &[s.shadow * (0.13 + 0.25 * look.dark)]);
                self.float(p, "lift", &[f32::from(u8::from(s.lit))]);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.active_texture(glow::TEXTURE0);
        }
        Ok(())
    }

    /// Frees everything while the context is still current.
    pub fn release(mut self) {
        // SAFETY: as in `draw`; the area is about to be unrealized.
        unsafe {
            for t in self
                .sharp
                .take()
                .into_iter()
                .chain(self.soft.take().into_iter().flatten())
            {
                self.discard(&t);
            }
            if let Some((_, texture, _)) = self.picture.take() {
                self.gl.delete_texture(texture);
            }
            for p in [self.scene, self.blur, self.copy, self.lens] {
                self.gl.delete_program(p);
            }
            self.gl.delete_vertex_array(self.array);
        }
    }
}

impl Renderer {
    pub(super) fn overlay_sample(&mut self, glass: &Glass, look: &Look) -> Result<Vec<u8>, Error> {
        use super::overlay::{H, W};
        let rect = [0., 0., W as f32, H as f32];
        let pane = Shape {
            rect,
            clip: rect,
            radius: 0.,
            weight: 1.,
            shadow: 0.,
            lit: false,
        };
        let gl = self.gl.clone();
        // SAFETY: dedicated current context, RGBA8 target and tightly packed rows.
        unsafe {
            let out = self.target(W, H, false)?;
            let result = self.draw((W, H, 1.), look, glass, &[pane], || {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(out.buffer));
            });
            let mut bytes = vec![0u8; (W * H * 4) as usize];
            if result.is_ok() {
                gl.read_pixels(
                    0,
                    0,
                    W,
                    H,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut bytes)),
                );
            }
            self.discard(&out);
            result?;
            for px in bytes.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            Ok(bytes
                .as_chunks::<{ W as usize * 4 }>()
                .0
                .iter()
                .rev()
                .flatten()
                .copied()
                .collect())
        }
    }
}
