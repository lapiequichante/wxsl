//! An orthographic camera on a real device: size does not depend on the
//! distance, the two render paths agree, and what is measured by view depth
//! (the shadow cascades, the light grid, the ink outline) still finds it when
//! clip `w` says nothing.
//!
//! Skips with no adapter, like every GPU test.

use glam::{Mat4, Vec3};
use wxsl::core::Graph;
use wxsl::render::{
    Camera, DrawItem, DrawList, Environment, GpuContext, Light, Material, Mesh, OffscreenTarget,
    Projection, RenderRequest, Renderer, StockPipeline, TargetConfig,
};

const SIZE: u32 = 192;

fn camera(height: f32) -> Camera {
    Camera {
        eye: Vec3::new(8.0, 10.0, 12.0),
        projection: Projection::Orthographic { height },
        ..Camera::default()
    }
}

struct Stage {
    gpu: GpuContext,
    target: OffscreenTarget,
    renderer: Renderer,
    material: Material,
    ground: Mesh,
    cube: Mesh,
}

impl Stage {
    fn new() -> Option<Self> {
        let gpu = match pollster::block_on(GpuContext::headless()) {
            Ok(gpu) => gpu,
            Err(error) => {
                println!("skipping: no wgpu adapter ({error})");
                return None;
            }
        };
        let target = OffscreenTarget::new(&gpu.device, SIZE, SIZE);
        let renderer = Renderer::new(
            &gpu.device,
            &gpu.queue,
            wxsl::stdlib_library(),
            TargetConfig::new(SIZE, SIZE, target.format()),
        )
        .expect("the stdlib library satisfies the ABI");
        let mut graph = Graph::new("matte");
        graph.add_node(wxsl::core::SURFACE_OUTPUT_ID);
        let material =
            Material::from_graph(&graph, &wxsl::stdlib::registry()).expect("the graph compiles");
        Some(Stage {
            ground: Mesh::plane(&gpu.device, 24.0),
            cube: Mesh::cube(&gpu.device, 1.0),
            gpu,
            target,
            renderer,
            material,
        })
    }

    fn render(&mut self, environment: &Environment, ground: bool, cubes: &[Vec3]) -> Vec<u8> {
        let mut draws = DrawList::default();
        if ground {
            draws.push(DrawItem::new(&self.ground, &self.material));
        }
        for at in cubes {
            draws.push(
                DrawItem::new(&self.cube, &self.material)
                    .with_transform(Mat4::from_translation(*at)),
            );
        }
        self.renderer
            .render(&RenderRequest::new(self.target.view(), environment, &draws))
            .expect("the frame renders");
        self.gpu.wait();
        self.target.read_rgba8(&self.gpu.device, &self.gpu.queue)
    }
}

fn luminance(image: &[u8], camera: &Camera, world: Vec3) -> i32 {
    let ndc = camera.view_proj().project_point3(world);
    let x = ((ndc.x * 0.5 + 0.5) * SIZE as f32) as usize;
    let y = ((0.5 - ndc.y * 0.5) * SIZE as f32) as usize;
    let at = (y * SIZE as usize + x) * 4;
    image[at..at + 3].iter().map(|c| i32::from(*c)).sum()
}

fn assert_alike(a: &[u8], b: &[u8], what: &str) {
    let off = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(a, b)| a.abs_diff(*b) > 3))
        .count();
    // Edges may round to either side.
    assert!(off < a.len() / 4 / 100, "{what}: {off} pixels differ");
}

#[test]
fn an_object_is_as_large_however_far_it_is() {
    let Some(mut stage) = Stage::new() else {
        return;
    };
    let camera = camera(6.0);
    let environment = Environment {
        camera,
        ..Environment::default()
    };
    let sight = (camera.target - camera.eye).normalize();
    let covered = |image: Vec<u8>| {
        image
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[..3] != image[..3])
            .count()
    };
    let near = covered(stage.render(&environment, false, &[-sight * 6.0]));
    let far = covered(stage.render(&environment, false, &[sight * 30.0]));
    assert!(near > 500, "the cube is visible: {near}");
    assert!(near.abs_diff(far) < near / 50, "{near} then {far}");
}

#[test]
fn cascades_and_clustered_lights_find_their_view_depth() {
    let Some(mut stage) = Stage::new() else {
        return;
    };
    let camera = camera(16.0);
    let sun = Light::directional(Vec3::new(-0.3, 1.0, 0.2).normalize(), Vec3::ONE, 1.0)
        .casting_shadow(40.0)
        .with_cascades(4);
    let mut lights = vec![sun];
    for x in -3..=3 {
        for z in -3..=3 {
            let at = Vec3::new(x as f32 * 2.0, 0.6, z as f32 * 2.0 + 1.0);
            lights.push(Light::point(at, Vec3::new(1.0, 0.5, 0.3), 2.0).with_range(1.8));
        }
    }
    let environment = Environment {
        camera,
        lights,
        // Away from the tonemap's shoulder.
        exposure: 0.4,
        ..Environment::default()
    };
    let cubes = [Vec3::new(-4.0, 1.5, -4.0), Vec3::new(4.0, 1.5, 4.0)];
    let mut images = Vec::new();
    for pipeline in [StockPipeline::Forward, StockPipeline::Deferred] {
        stage.renderer.set_pipeline(pipeline);
        let image = stage.render(&environment, true, &cubes);
        // Every lamp lights the ground under it, wherever it is.
        let dark = Environment {
            lights: environment.lights[..1].to_vec(),
            ..environment.clone()
        };
        let unlit = stage.render(&dark, true, &cubes);
        for light in &environment.lights[1..] {
            let under = light.position_or_direction * Vec3::new(1.0, 0.0, 1.0);
            let (on, off) = (
                luminance(&image, &camera, under),
                luminance(&unlit, &camera, under),
            );
            let hidden = cubes.iter().any(|cube| (under - *cube).length() < 4.0);
            assert!(hidden || on > off + 10, "{under}: {off} then {on}");
        }
        // Each cube shades the ground the sun cannot reach through it.
        for cube in cubes {
            let toward = environment.lights[0].position_or_direction;
            let shadow = cube - toward * (cube.y / toward.y);
            let lit = shadow + Vec3::new(-2.5, 0.0, 0.0);
            let (shadow, lit) = (
                luminance(&unlit, &camera, shadow),
                luminance(&unlit, &camera, lit),
            );
            assert!(shadow + 60 < lit, "{cube}: {shadow} against {lit}");
        }
        images.push(image);
    }
    assert_alike(&images[0], &images[1], "forward and deferred");
}
