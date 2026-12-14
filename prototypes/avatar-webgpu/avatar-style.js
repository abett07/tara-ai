// Premium avatar material/lighting spec (pure data, no Three.js import so
// node tests can pin it). Consumed by avatar-threejs.js, which turns these
// specs into MeshPhysicalMaterial + lights. Owner premium spec 2026-12-14:
// Cloud pearl (not pink), Bean sage (not orange), ACES tone mapping, warm
// key + cool fill + rim + hemisphere 0.55, PCFSoft shadows + contact blob,
// body rough 0.42 / clearcoat 0.55, eye rough 0.12 / clearcoat 1, glint
// emissive, gradient blush.

export const BODY_COLORS = {
  cloud: '#F4F7FB', // pearl — overrides the GLB pink body
  bean: '#7FB069', // sage — overrides the GLB orange body
};

export const LIGHTING = {
  hemisphere: { sky: '#FFFFFF', ground: '#33415C', intensity: 0.55 },
  key: { color: '#FFE3C2', intensity: 2.6, position: [2.5, 3.5, 4.0] }, // warm
  fill: { color: '#BCD6FF', intensity: 0.7, position: [-3.0, 1.0, 2.5] }, // cool
  rim: { color: '#DCEBFF', intensity: 1.4, position: [-1.5, 2.5, -3.0] },
};

export const RENDERER_SPEC = {
  toneMapping: 'ACESFilmic',
  toneMappingExposure: 1.06,
  shadowMap: 'PCFSoft',
  contactShadow: true,
};

// Material spec per GLB material name. `color: null` keeps the GLB color;
// body color is overridden per character via BODY_COLORS when present.
export function materialSpecFor(materialName, character) {
  switch (materialName) {
    case 'body':
      return {
        color: BODY_COLORS[character] ?? null,
        roughness: 0.42,
        clearcoat: 0.55,
        clearcoatRoughness: 0.35,
        castShadow: true,
      };
    case 'eye':
      return {
        color: null,
        roughness: 0.12,
        clearcoat: 1.0,
        clearcoatRoughness: 0.08,
        castShadow: false,
      };
    case 'glint':
      return {
        color: '#FFFFFF',
        roughness: 0.2,
        clearcoat: 0.0,
        emissive: '#FFFFFF',
        emissiveIntensity: 0.9,
        castShadow: false,
      };
    case 'cheek':
      // Gradient blush: radial alpha texture generated in avatar-threejs.js.
      return {
        color: '#F48FB1',
        roughness: 0.6,
        clearcoat: 0.0,
        gradientBlush: true,
        transparent: true,
        castShadow: false,
      };
    case 'mouth':
      return {
        color: null,
        roughness: 0.45,
        clearcoat: 0.3,
        clearcoatRoughness: 0.3,
        castShadow: false,
      };
    default:
      return {
        color: null,
        roughness: 0.42,
        clearcoat: 0.55,
        clearcoatRoughness: 0.35,
        castShadow: true,
      };
  }
}
