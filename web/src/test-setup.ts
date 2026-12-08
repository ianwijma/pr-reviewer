import "@testing-library/jest-dom/vitest";

// jsdom does not implement scrolling; the router calls it on navigation.
window.scrollTo = () => {};

// cmdk (the command palette) needs these two; jsdom has neither.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};
Element.prototype.scrollIntoView ??= () => {};
