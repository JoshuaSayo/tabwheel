import {
  AmbientLight, DirectionalLight, ExtrudeGeometry, Float32BufferAttribute, Group, Mesh, MeshBasicMaterial,
  MeshPhongMaterial, OrthographicCamera, RingGeometry, Scene, Shape, Vector3, WebGLRenderer,
} from 'three';

// Same 500-unit layout as the SVG. One mesh per key, with a shared bevel profile.
function makeKey(step) {
  const up = Math.PI / 2;
  const half = step / 2 - 0.018;
  const shape = new Shape();
  shape.absarc(0, 0, 211, up - half, up + half, false);
  shape.absarc(0, 0, 105, up + half - 0.014, up - half + 0.014, true);
  shape.closePath();
  const geometry = new ExtrudeGeometry(shape, {
    curveSegments: 28, depth: 22, bevelThickness: 2.6, bevelSize: 1.8, bevelSegments: 4,
  });
  // Darken the inner edge and let the outer rim catch the light.
  const vertices = geometry.getAttribute('position');
  const colors = [];
  for (let i = 0; i < vertices.count; i++) {
    const radius = Math.hypot(vertices.getX(i), vertices.getY(i));
    const brightness = 0.28 + 0.72 * (radius - 100) / 115;
    colors.push(brightness, brightness, brightness);
  }
  geometry.setAttribute('color', new Float32BufferAttribute(colors, 3));
  return geometry;
}

export function createWheel(dial, context, images, initial) {
  const renderer = new WebGLRenderer({ canvas: context.canvas, context, alpha: true, antialias: true });
  const scene = new Scene();
  const camera = new OrthographicCamera(-250, 250, 250, -250, 1, 1200);
  camera.position.z = 650;
  const wheel = new Group();
  scene.add(wheel, new AmbientLight(0xd9e6ff, 1.15));
  function light(color, intensity, x, y, z) {
    const source = new DirectionalLight(color, intensity);
    source.position.set(x, y, z);
    scene.add(source);
  }
  light(0xfff2e6, 2.5, -3, 6, 5);
  light(0x82a8ff, 2.4, 5, -2, 1);
  light(0xff6825, 3.8, -5, -4, -1);

  const step = 2 * Math.PI / images.length;
  const geometry = makeKey(step);
  const face = new MeshPhongMaterial({ vertexColors: true, color: 0x1c2841, specular: 0x333e58, shininess: 36 });
  const bevel = new MeshPhongMaterial({ color: 0x344560, specular: 0x8796b0, shininess: 18 });
  const active = new MeshPhongMaterial({ vertexColors: true, color: 0xff6729, specular: 0xffbf74, shininess: 22 });
  const edge = new MeshPhongMaterial({ color: 0xff763d, specular: 0xffdfc4, shininess: 15 });
  const normal = [face, bevel];
  const lit = [active, edge];
  const marker = new Mesh(
    new RingGeometry(205, 209, 40, 1, Math.PI / 2 - step / 2 + 0.04, step - 0.08),
    new MeshBasicMaterial({ color: 0xffddb0 }),
  );
  marker.position.z = 25;
  const keys = images.map((image, i) => {
    const mesh = new Mesh(geometry, normal);
    mesh.rotation.z = -i * step;
    wheel.add(mesh);
    const x = Math.sin(step * i), y = Math.cos(step * i);
    return { mesh, image, x, y, lift: i === initial ? 1 : 0 };
  });

  let selected = initial;
  let pitch = -0.23, yaw = 0.18;
  wheel.rotation.set(pitch, yaw, 0);
  let visible = false, frame = 0, previous = 0;
  const center = new Vector3();
  function schedule() {
    if (visible && !frame) frame = requestAnimationFrame(draw);
  }
  function draw(time) {
    frame = 0;
    const dt = previous ? Math.min(0.05, (time - previous) / 1000) : 1 / 60;
    previous = time;
    let moving = false;
    function approach(value, target) {
      if (Math.abs(value - target) < 0.001) return target;
      moving = true;
      return value + (target - value) * (1 - Math.exp(-18 * dt));
    }
    wheel.rotation.x = approach(wheel.rotation.x, pitch);
    wheel.rotation.y = approach(wheel.rotation.y, yaw);
    keys.forEach((key, i) => {
      key.lift = approach(key.lift, i === selected ? 1 : 0);
      key.mesh.position.set(key.x * key.lift * 10, key.y * key.lift * 10, -22 + key.lift * 27);
    });
    renderer.render(scene, camera);
    // Project the raised keys into the HTML layer so the original icons stay crisp.
    for (const { image, mesh, x, y } of keys) {
      center.set(0, 158, 25).applyMatrix4(mesh.matrixWorld);
      // An icon is 50 units wide. Translate percentages refer to that width.
      image.style.translate = (center.x - x * 158) * 2 + '% ' + (y * 158 - center.y) * 2 + '%';
    }
    dial.classList.add('has-depth');
    if (moving) schedule();
    else previous = 0;
  }
  function select(i) {
    keys[selected].mesh.material = normal;
    keys[i].mesh.material = lit;
    keys[i].mesh.add(marker);
    selected = i;
    schedule();
  }
  select(initial);
  const resize = new ResizeObserver(() => {
    const size = Math.min(1140, Math.round(dial.clientWidth * Math.min(devicePixelRatio, 2)));
    if (size && (size !== context.canvas.width || size !== context.canvas.height)) {
      renderer.setSize(size, size, false);
      schedule();
    }
  });
  const visibility = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    if (visible) schedule();
    else { cancelAnimationFrame(frame); frame = 0; }
  });
  resize.observe(dial);
  visibility.observe(dial);
  return {
    select,
    tilt(x, y) {
      pitch = -0.23 + y * 0.44;
      yaw = 0.18 - x * 0.5;
      schedule();
    },
    dispose() {
      visibility.disconnect();
      resize.disconnect();
      cancelAnimationFrame(frame);
      geometry.dispose();
      marker.geometry.dispose();
      for (const material of [...normal, ...lit, marker.material]) material.dispose();
      renderer.dispose();
    },
  };
}
