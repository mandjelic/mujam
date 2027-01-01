// Fits the colours of a dictionary to the dark theme. Dictionaries are made for white paper: their black and navy
// text cannot be read on a dark page, and their white and yellow boxes glare.

/** Red, green, blue and opacity from 0 to 1, or nothing for a colour in another notation. */
function parts(colour) {
  const found = /^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)$/.exec(colour);
  return found && [found[1] / 255, found[2] / 255, found[3] / 255, Number(found[4] ?? 1)];
}

/** How bright the eye finds a colour, from 0 to 1, as the contrast rules of the web have it. */
function brightness([r, g, b]) {
  const linear = one => one <= 0.04045 ? one / 12.92 : ((one + 0.055) / 1.055) ** 2.4;
  return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
}

/** The same hue with another lightness, and no more saturation than `most`. */
function withLightness([r, g, b], lightness, most = 1) {
  const high = Math.max(r, g, b);
  const low = Math.min(r, g, b);
  const middle = (high + low) / 2;
  const range = high - low;
  const saturation = range ? Math.min(most, range / (1 - Math.abs(2 * middle - 1))) : 0;
  const reach = saturation * (1 - Math.abs(2 * lightness - 1));
  return [r, g, b].map(one => lightness + (range ? (one - middle) / range : 0) * reach);
}

const written = (rgb, opacity = 1) =>
  `rgba(${rgb.map(one => Math.round(Math.min(1, Math.max(0, one)) * 255)).join(', ')}, ${opacity})`;

/** A colour for text that is bright enough on a dark ground. */
export function textOnDark(colour) {
  const from = parts(colour);
  if (!from || brightness(from) >= 0.3) return colour;
  const middle = (Math.max(...from.slice(0, 3)) + Math.min(...from.slice(0, 3))) / 2;
  // Black becomes nearly white, and a dark colour a light one of the same hue.
  let lightness = Math.max(middle, 0.87 * (1 - middle));
  let to = withLightness(from, lightness, 0.7);
  while (brightness(to) < 0.3 && lightness < 1) to = withLightness(from, lightness += 0.04, 0.7);
  return written(to, from[3]);
}

/** A dark colour for a box. A white one is left out, because it is only the paper. */
export function boxOnDark(colour) {
  const from = parts(colour);
  if (!from || !from[3] || brightness(from) <= 0.12) return colour;
  return Math.min(...from.slice(0, 3)) > 0.93 ? 'transparent' : written(withLightness(from, 0.2, 0.5), from[3]);
}

const lineOnDark = colour => {
  const from = parts(colour);
  return from && from[3] ? written(withLightness(from, 0.36, 0.5), from[3]) : colour;
};

/** Changes the elements under `body`. All colours are read first, because children take over those of parents. */
export function fitToDark(body) {
  const view = body.ownerDocument.defaultView;
  const changes = [];
  for (const element of body.querySelectorAll('*')) {
    const now = view.getComputedStyle(element);
    const change = (name, fit) => {
      const colour = now.getPropertyValue(name);
      const fitted = fit(colour);
      if (fitted !== colour) changes.push([element, name, fitted]);
    };
    change('color', textOnDark);
    change('background-color', boxOnDark);
    for (const side of ['top', 'right', 'bottom', 'left']) {
      if (now.getPropertyValue(`border-${side}-style`) !== 'none') change(`border-${side}-color`, lineOnDark);
    }
  }
  for (const [element, name, colour] of changes) element.style.setProperty(name, colour, 'important');
}
