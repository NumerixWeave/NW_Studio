/**
 * The picture of results, drawn with vtk.js. This is the only file that knows vtk.js: the panel
 * around it works with the few functions of `Picture`, also in tests, where nothing can be drawn.
 */

import "@kitware/vtk.js/Rendering/Profiles/Geometry.js";
import "@kitware/vtk.js/Rendering/Profiles/Volume.js";
import vtkDataArray from "@kitware/vtk.js/Common/Core/DataArray.js";
import vtkImageData from "@kitware/vtk.js/Common/DataModel/ImageData.js";
import vtkPiecewiseFunction from "@kitware/vtk.js/Common/DataModel/PiecewiseFunction.js";
import vtkPolyData from "@kitware/vtk.js/Common/DataModel/PolyData.js";
import vtkOrientationMarkerWidget from "@kitware/vtk.js/Interaction/Widgets/OrientationMarkerWidget.js";
import vtkActor from "@kitware/vtk.js/Rendering/Core/Actor.js";
import vtkAxesActor from "@kitware/vtk.js/Rendering/Core/AxesActor.js";
import vtkColorTransferFunction from "@kitware/vtk.js/Rendering/Core/ColorTransferFunction.js";
import vtkImageMapper from "@kitware/vtk.js/Rendering/Core/ImageMapper.js";
import { SlicingMode } from "@kitware/vtk.js/Rendering/Core/ImageMapper/Constants.js";
import vtkImageSlice from "@kitware/vtk.js/Rendering/Core/ImageSlice.js";
import vtkMapper from "@kitware/vtk.js/Rendering/Core/Mapper.js";
import vtkGenericRenderWindow from "@kitware/vtk.js/Rendering/Misc/GenericRenderWindow.js";
import vtkOpenGLHardwareSelector from "@kitware/vtk.js/Rendering/OpenGL/HardwareSelector.js";
import type { vtkOpenGLRenderWindow } from "@kitware/vtk.js/Rendering/OpenGL/RenderWindow.js";

import { axesOfLayer, type Grid, type Surface } from "../platform/run_results.ts";
import { sharesIn } from "./result_shape.ts";
import { pngOf, sheetOf } from "./result_sheet.ts";
import { COLOURS, type Colours, type Picture, type Spot } from "./result_view.ts";

type Point = [number, number, number];

const BACKGROUND: Point = [0.153, 0.133, 0.114];
const NO_NUMBER: [number, number, number, number] = [0.5, 0.5, 0.5, 1];
const CELLS = 1;
/** Pixels that a click may move. */
const STILL = 4;
const TURN = 15;
/** Enough to lift the mark out of a steep face, too little to show it through a thin part. */
const MARK_IN_FRONT = -600;
const MARK_SIZE = 11;
/** Behind the mark, and in front of the faces. Not one of the colours of the scale. */
const SELECTED = { front: -300, size: 7, color: [0.93, 0.35, 0.78] as Point, opacity: 0.6 };
const OUTLINE = { color: [0.86, 0.78, 0.63] as Point, opacity: 0.45 };
/** Of the part while something inside of it is drawn. */
const SEE_THROUGH = 0.25;
/** Of a layer. Faces of a surface are never more. */
const MOST_CELLS = 1_000_000;

export function createPicture(host: HTMLElement): Picture {
  if (!document.createElement("canvas").getContext("webgl2")) {
    throw new Error("This window cannot draw in 3D. The value at a place can still be read.");
  }
  const view = vtkGenericRenderWindow.newInstance({ background: BACKGROUND, listenWindowResize: false });
  view.setContainer(host);
  const renderer = view.getRenderer();
  const renderWindow = view.getRenderWindow();
  const api = view.getApiSpecificRenderWindow() as vtkOpenGLRenderWindow;
  const colours = vtkColorTransferFunction.newInstance();
  colours.setNanColor(...NO_NUMBER);
  const opacity = vtkPiecewiseFunction.newInstance();
  const axes = vtkOrientationMarkerWidget.newInstance({ actor: vtkAxesActor.newInstance(), interactor: view.getInteractor() });
  axes.setEnabled(true);
  axes.setViewportCorner(vtkOrientationMarkerWidget.Corners.BOTTOM_LEFT);
  axes.setViewportSize(0.14);
  axes.setMinPixelSize(60);
  axes.setMaxPixelSize(140);

  let surface: { data: Surface; poly: ReturnType<typeof vtkPolyData.newInstance>; actor: ReturnType<typeof vtkActor.newInstance> } | null = null;
  let layer: { slice: ReturnType<typeof vtkImageSlice.newInstance>; grid: Grid; axis: number; place: number } | null = null;
  let mark: ReturnType<typeof vtkActor.newInstance> | null = null;
  let selected: ReturnType<typeof vtkActor.newInstance> | null = null;
  /** What is drawn inside of the part. */
  let inside: ReturnType<typeof vtkActor.newInstance> | null = null;
  /** Edges of the part before the displacement. */
  let outline: ReturnType<typeof vtkActor.newInstance> | null = null;
  let scale: Colours = COLOURS;
  let hasLines = true;
  let picked: (spot: Spot) => void = () => {};
  let isGone = false;

  const render = (): void => {
    if (!isGone) renderWindow.render();
  };
  const watcher = new ResizeObserver(() => {
    if (!isGone && host.clientWidth > 0 && host.clientHeight > 0) view.resize();
  });
  watcher.observe(host);

  function whole(): void {
    const camera = renderer.getActiveCamera();
    camera.setFocalPoint(0, 0, 0);
    camera.setPosition(1.1, -1.7, 1.1);
    camera.setViewUp(0, 0, 1);
    renderer.resetCamera();
    camera.zoom(1.2);
    render();
  }

  function setColours(low: number, high: number): void {
    colours.removeAllPoints();
    const width = widthOf(low, high);
    for (const { at, rgb } of scale) colours.addRGBPoint(low + at * width, rgb[0] / 255, rgb[1] / 255, rgb[2] / 255);
    colours.setMappingRange(low, low + width);
    colours.updateRange();
  }

  /** The line of sight under a point of the canvas, in pixels of the screen from its lower left. */
  function sight(x: number, y: number): [Point, Point] {
    // vtk.js gives typed arrays, which the shell would get as objects.
    const near = Array.from(api.displayToWorld(x, y, 0, renderer)) as Point;
    const far = Array.from(api.displayToWorld(x, y, 1, renderer)) as Point;
    return [near, [far[0] - near[0], far[1] - near[1], far[2] - near[2]]];
  }

  async function pick(x: number, y: number): Promise<void> {
    if (layer) {
      const { grid, axis, place } = layer;
      const [from, along] = sight(x, y);
      const centre = grid.origin[axis]! + (place + 0.5) * grid.spacing[axis]!;
      const t = (centre - from[axis]!) / along[axis]!;
      const point = from.map((start, i) => start + t * along[i]!) as Point;
      const cell = point.map((p, i) => (i === axis ? place : Math.floor((p - grid.origin[i]!) / grid.spacing[i]!)));
      if (cell.every((n, i) => n >= 0 && n < grid.shape[i]!)) picked({ cell, point });
      return;
    }
    if (!surface) return;
    const { data, actor } = surface;
    const selector = vtkOpenGLHardwareSelector.newInstance({ captureZValues: false });
    selector.attach(api, renderer);
    selector.setFieldAssociation(CELLS);
    const hadEdges = actor.getProperty().getEdgeVisibility();
    actor.getProperty().setEdgeVisibility(false);
    mark?.setVisibility(false);
    selected?.setVisibility(false);
    outline?.setVisibility(false);
    showInside(false);
    let face: number | undefined;
    try {
      const seen = await selector.getSourceDataAsync(renderer, x, y, x, y);
      face = seen ? seen.generateSelection(x, y, x, y)?.[0]?.getSelectionList()[0] : undefined;
    } finally {
      selector.delete();
      if (!isGone) {
        actor.getProperty().setEdgeVisibility(hadEdges);
        mark?.setVisibility(true);
        selected?.setVisibility(true);
        outline?.setVisibility(true);
        showInside(true);
        render();
      }
    }
    if (isGone || face === undefined || face < 0 || face >= data.owner.length) return;
    const [from, along] = sight(x, y);
    const corner = (n: number): Point => [0, 1, 2].map((i) => data.places[12 * face + 3 * n + i]!) as Point;
    // A face that is not flat is drawn as two triangles.
    const hits = [[0, 1, 2], [0, 2, 3]].map((corners) => {
      const [a, b, c] = corners.map(corner) as [Point, Point, Point];
      const point = meeting(from, along, a, b, c);
      const least = Math.min(...sharesIn(a, b, c, point));
      return { point, inside: Number.isNaN(least) ? -Infinity : least };
    });
    picked({ face, point: (hits[1]!.inside > hits[0]!.inside ? hits[1]! : hits[0]!).point });
  }

  let down: { x: number; y: number } | null = null;
  const onDown = (event: PointerEvent): void => {
    down = event.button === 0 ? { x: event.clientX, y: event.clientY } : null;
  };
  const onUp = (event: PointerEvent): void => {
    const start = down;
    down = null;
    if (!start || Math.hypot(event.clientX - start.x, event.clientY - start.y) > STILL) return;
    const box = host.getBoundingClientRect();
    const [width, height] = api.getSize();
    const x = Math.floor(((event.clientX - box.left) / box.width) * width);
    const y = Math.floor((1 - (event.clientY - box.top) / box.height) * height);
    pick(x, y).catch((error: unknown) => console.warn("[result_picture] the click was not read:", error));
  };
  const onKey = (event: KeyboardEvent): void => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const camera = renderer.getActiveCamera();
    const moves: Record<string, () => void> = {
      ArrowLeft: () => camera.azimuth(TURN),
      ArrowRight: () => camera.azimuth(-TURN),
      ArrowUp: () => camera.elevation(-TURN),
      ArrowDown: () => camera.elevation(TURN),
      "+": () => camera.dolly(1.2),
      "=": () => camera.dolly(1.2),
      "-": () => camera.dolly(1 / 1.2),
    };
    const move = moves[event.key];
    // The keys of vtk.js, such as the one that shows edges only, are not offered.
    event.stopImmediatePropagation();
    if (!move) return;
    event.preventDefault();
    move();
    camera.orthogonalizeViewUp();
    renderer.resetCameraClippingRange();
    render();
  };
  host.addEventListener("pointerdown", onDown, true);
  host.addEventListener("pointerup", onUp, true);
  host.addEventListener("keydown", onKey, true);
  host.addEventListener("keypress", stop, true);

  function dropSelected(): void {
    if (selected) renderer.removeActor(selected);
    selected?.getMapper()?.delete();
    selected?.delete();
    selected = null;
  }

  /** With false the picture is as without it. */
  function showInside(isShown: boolean): void {
    inside?.setVisibility(isShown);
    surface?.actor.getProperty().setOpacity(inside && isShown ? SEE_THROUGH : 1);
  }

  function dropOutline(): void {
    if (outline) renderer.removeActor(outline);
    outline?.getMapper()?.delete();
    outline?.delete();
    outline = null;
  }

  function dropInside(): void {
    if (inside) renderer.removeActor(inside);
    inside?.getMapper()?.delete();
    inside?.delete();
    inside = null;
  }

  /** Four corners for each cell of the layer that is marked. */
  function cellsOf({ grid, axis, place }: NonNullable<typeof layer>, marks: Uint8Array): number[] {
    const [first, second] = axesOfLayer(axis);
    const corners: number[] = [];
    marks.forEach((isIn, n) => {
      if (!isIn) return;
      for (const [a, b] of [[0, 0], [1, 0], [1, 1], [0, 1]] as const) {
        const cell: Point = [0, 0, 0];
        cell[axis] = place + 0.5;
        cell[first] = (n % grid.shape[first]!) + a;
        cell[second] = Math.floor(n / grid.shape[first]!) + b;
        corners.push(...cell.map((x, i) => grid.origin[i]! + x * grid.spacing[i]!));
      }
    });
    return corners;
  }

  function dropSurface(): void {
    if (!surface) return;
    renderer.removeActor(surface.actor);
    surface.actor.getMapper()?.delete();
    surface.actor.delete();
    surface.poly.delete();
    surface = null;
  }

  function addSurface(data: Surface): void {
    const faces = data.owner.length;
    const cells = new Uint32Array(faces * 5);
    for (let face = 0; face < faces; face++) {
      const first = 4 * face;
      const isTriangle = data.nodes[first + 2] === data.nodes[first + 3];
      cells.set([4, first, first + 1, first + 2, isTriangle ? first + 2 : first + 3], 5 * face);
    }
    const poly = vtkPolyData.newInstance();
    poly.getPoints().setData(data.places, 3);
    poly.getPolys().setData(cells);
    const mapper = vtkMapper.newInstance({ interpolateScalarsBeforeMapping: true, useLookupTableScalarRange: true });
    mapper.setLookupTable(colours);
    mapper.setInputData(poly);
    const actor = vtkActor.newInstance();
    actor.setMapper(mapper);
    const look = actor.getProperty();
    look.setInterpolationToFlat();
    // Mostly without shadows, so that the colours stay near those of the scale.
    look.setAmbient(0.75);
    look.setDiffuse(0.3);
    look.setEdgeVisibility(hasLines);
    look.setEdgeColor(0.09, 0.22, 0.24);
    renderer.addActor(actor);
    surface = { data, poly, actor };
    showInside(true);
  }

  /** The same faces with their corners elsewhere. What is selected on them goes with them. */
  function movePlaces(data: Surface): void {
    const drawn = surface!;
    for (const poly of [drawn.poly, selected?.getMapper()?.getInputData() as typeof drawn.poly | undefined]) {
      poly?.getPoints().setData(data.places, 3);
      poly?.modified();
    }
    drawn.data = data;
  }

  return {
    useColours(next) {
      scale = next;
    },
    showLines(isShown) {
      hasLines = isShown;
      surface?.actor.getProperty().setEdgeVisibility(isShown);
    },
    showSurface(data, values, low, high) {
      const isFirst = surface === null;
      const isNew = surface?.data.nodes !== data.nodes;
      setColours(low, high);
      if (isNew) {
        dropSelected();
        dropSurface();
        addSurface(data);
      } else if (surface!.data !== data) movePlaces(data);
      surface!.poly.getPointData().setScalars(vtkDataArray.newInstance({ name: "values", values }));
      surface!.poly.modified();
      renderer.resetCameraClippingRange();
      if (isFirst) whole();
      else render();
    },
    showLayer(grid, axis, place, values, low, high) {
      const isNew = layer === null;
      setColours(low, high);
      if (!layer) addFrame(grid, (actor) => renderer.addActor(actor));
      if (layer?.axis !== axis || layer.place !== place) dropSelected();
      const slice = layer?.slice ?? vtkImageSlice.newInstance();
      const shape: Point = [...grid.shape];
      shape[axis] = 1;
      // The points of an image are the middles of the cells.
      const origin = grid.origin.map((start, i) => start + (i === axis ? place + 0.5 : 0.5) * grid.spacing[i]!) as Point;
      const image = vtkImageData.newInstance({ origin, spacing: grid.spacing });
      image.setDimensions(shape);
      // An image has no colour for a missing number. So such a cell gets a number far below the
      // range, where nothing is drawn, and all others are kept within the range.
      const width = widthOf(low, high);
      const none = low - width;
      const drawn = values.map((x) => (Number.isNaN(x) ? none : Math.min(Math.max(x, low), low + width)));
      opacity.removeAllPoints();
      for (const [at, share] of [[none, 0], [low - 0.6 * width, 0], [low - 0.4 * width, 1], [low + width, 1]] as const) {
        opacity.addPoint(at, share);
      }
      image.getPointData().setScalars(vtkDataArray.newInstance({ name: "values", values: drawn }));
      const mapper = vtkImageMapper.newInstance();
      mapper.setInputData(image);
      mapper.setSlicingMode([SlicingMode.I, SlicingMode.J, SlicingMode.K][axis]!);
      mapper.setSlice(0);
      const before = slice.getMapper();
      slice.setMapper(mapper);
      before?.delete();
      const look = slice.getProperty();
      look.setRGBTransferFunction(0, colours);
      look.setPiecewiseFunction(0, opacity);
      look.setUseLookupTableScalarRange(true);
      look.setInterpolationTypeToNearest();
      if (isNew) renderer.addViewProp(slice);
      layer = { slice, grid, axis, place };
      if (isNew) whole();
      else render();
    },
    mark(point) {
      if (mark) renderer.removeActor(mark);
      mark?.delete();
      mark = null;
      if (point) {
        const poly = vtkPolyData.newInstance();
        poly.getPoints().setData(Float32Array.from(point), 3);
        poly.getVerts().setData(Uint32Array.from([1, 0]));
        const mapper = vtkMapper.newInstance({ scalarVisibility: false });
        mapper.setInputData(poly);
        mapper.setResolveCoincidentTopologyToPolygonOffset();
        mapper.setRelativeCoincidentTopologyPointOffsetParameters({ factor: 0, offset: MARK_IN_FRONT });
        mark = vtkActor.newInstance();
        mark.setMapper(mapper);
        mark.getProperty().set({ color: [1, 1, 1], pointSize: MARK_SIZE, lighting: false });
        renderer.addActor(mark);
      }
      render();
    },
    highlight(of, marks) {
      dropSelected();
      const isNone = !marks?.includes(1);
      if (!marks || isNone || (!surface && !layer)) {
        render();
        return true;
      }
      const poly = vtkPolyData.newInstance();
      const isPoints = surface !== null && of === "nodes";
      if (surface) {
        poly.getPoints().setData(surface.data.places, 3);
        const chosen: number[] = [];
        if (isPoints) marks.forEach((isIn, corner) => isIn && chosen.push(1, corner));
        else for (let n = 0; n < marks.length; n += 4) if (marks[n]) chosen.push(4, n, n + 1, n + 2, n + 3);
        (isPoints ? poly.getVerts() : poly.getPolys()).setData(Uint32Array.from(chosen));
      } else {
        if (marks.reduce((sum, isIn) => sum + isIn, 0) > MOST_CELLS) {
          poly.delete();
          render();
          return false;
        }
        const corners = Float32Array.from(cellsOf(layer!, marks));
        poly.getPoints().setData(corners, 3);
        poly.getPolys().setData(squares(corners.length / 12));
      }
      const mapper = vtkMapper.newInstance({ scalarVisibility: false });
      mapper.setInputData(poly);
      mapper.setResolveCoincidentTopologyToPolygonOffset();
      mapper.setRelativeCoincidentTopologyPointOffsetParameters({ factor: 0, offset: SELECTED.front });
      mapper.setRelativeCoincidentTopologyPolygonOffsetParameters({ factor: -1, offset: -1 });
      selected = vtkActor.newInstance();
      selected.setMapper(mapper);
      selected.getProperty().set({ color: SELECTED.color, pointSize: SELECTED.size, opacity: isPoints ? 1 : SELECTED.opacity, lighting: false });
      renderer.addActor(selected);
      render();
      return true;
    },
    outline(places) {
      dropOutline();
      if (places && places.length > 0) {
        const poly = vtkPolyData.newInstance();
        poly.getPoints().setData(places, 3);
        poly.getLines().setData(Uint32Array.from({ length: places.length / 2 }, (_, n) => (n % 3 === 0 ? 2 : 2 * Math.floor(n / 3) + (n % 3) - 1)));
        const mapper = vtkMapper.newInstance({ scalarVisibility: false });
        mapper.setInputData(poly);
        outline = vtkActor.newInstance();
        outline.setMapper(mapper);
        outline.getProperty().set({ ...OUTLINE, lighting: false });
        renderer.addActor(outline);
        renderer.resetCameraClippingRange();
      }
      render();
    },
    drawInside(faces) {
      dropInside();
      if (faces && faces.colours.length > 0) {
        const poly = vtkPolyData.newInstance();
        poly.getPoints().setData(faces.places, 3);
        poly.getPolys().setData(squares(faces.places.length / 12));
        poly.getCellData().setScalars(vtkDataArray.newInstance({ name: "colours", values: faces.colours, numberOfComponents: 3 }));
        const mapper = vtkMapper.newInstance();
        mapper.setInputData(poly);
        mapper.setScalarModeToUseCellData();
        mapper.setColorModeToDirectScalars();
        // In front of the faces of the part that lie at the same place.
        mapper.setResolveCoincidentTopologyToPolygonOffset();
        mapper.setRelativeCoincidentTopologyPolygonOffsetParameters({ factor: -1, offset: -1 });
        inside = vtkActor.newInstance();
        inside.setMapper(mapper);
        inside.getProperty().set({ ambient: 0.6, diffuse: 0.45 });
        inside.getProperty().setInterpolationToFlat();
        renderer.addActor(inside);
      }
      showInside(true);
      render();
    },
    onPick(listener) {
      picked = listener;
    },
    whole,
    frame(times) {
      const [width, height] = api.getSize();
      return { width: width * times, height: height * times, ratio: (width * times) / (host.clientWidth || width) };
    },
    look() {
      const camera = renderer.getActiveCamera();
      return {
        position: [...camera.getPosition()] as Point,
        target: [...camera.getFocalPoint()] as Point,
        up: [...camera.getViewUp()] as Point,
        angle: camera.getViewAngle(),
        background: BACKGROUND,
        missing: [NO_NUMBER[0], NO_NUMBER[1], NO_NUMBER[2]],
        colours: scale.map(({ at, rgb }) => [at, rgb[0] / 255, rgb[1] / 255, rgb[2] / 255]),
      };
    },
    async png(frame, texts, withMark) {
      if (isGone) throw new Error("The results are closed.");
      const [width, height] = api.getSize();
      const canvas = api.getCanvas()!;
      let sheet: HTMLCanvasElement;
      // All of it happens before the browser shows the page again, so the screen does not flicker,
      // and what was drawn is still there to be copied. The function of vtk.js for this needs a
      // copy of the canvas in the page meanwhile, and does not say when a size is too large.
      try {
        mark?.setVisibility(withMark);
        selected?.setVisibility(false);
        showInside(false);
        mark?.getProperty().setPointSize((MARK_SIZE * frame.width) / width);
        api.setSize(frame.width, frame.height);
        api.traverseAllPasses();
        const context = canvas.getContext("webgl2");
        if (!context || context.isContextLost() || context.drawingBufferWidth !== frame.width || context.drawingBufferHeight !== frame.height) {
          throw new Error("This window cannot draw a picture of this size.");
        }
        sheet = sheetOf(canvas, frame, texts, {
          font: getComputedStyle(host).fontFamily,
          background: `rgb(${BACKGROUND.map((share) => Math.round(share * 255)).join(",")})`,
          colours: scale,
        });
      } finally {
        mark?.setVisibility(true);
        selected?.setVisibility(true);
        showInside(true);
        mark?.getProperty().setPointSize(MARK_SIZE);
        api.setSize(width, height);
        render();
      }
      return pngOf(sheet);
    },
    destroy() {
      if (isGone) return;
      isGone = true;
      watcher.disconnect();
      host.removeEventListener("pointerdown", onDown, true);
      host.removeEventListener("pointerup", onUp, true);
      host.removeEventListener("keydown", onKey, true);
      host.removeEventListener("keypress", stop, true);
      axes.setEnabled(false);
      axes.delete();
      dropSelected();
      dropInside();
      dropOutline();
      dropSurface();
      layer = null;
      renderer.removeAllViewProps();
      const interactor = view.getInteractor();
      view.setContainer(null as unknown as HTMLElement);
      // Not done by the view: it would listen to the page for ever.
      interactor.delete();
      view.delete();
      host.replaceChildren();
    },
  };
}

/** Squares of four corners each, one after the other. */
function squares(count: number): Uint32Array {
  return Uint32Array.from({ length: count * 5 }, (_, n) => (n % 5 === 0 ? 4 : 4 * Math.floor(n / 5) + (n % 5) - 1));
}

/** One number everywhere has no range; it gets the colour of the lowest. */
function widthOf(low: number, high: number): number {
  return high > low ? high - low : Math.max(Math.abs(low), 1) * 1e-6;
}

function stop(event: Event): void {
  event.stopImmediatePropagation();
}

/** Where a line of sight meets the plane of three corners. */
function meeting(from: Point, along: Point, a: Point, b: Point, c: Point): Point {
  const minus = (p: Point, q: Point): Point => [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
  const dot = (p: Point, q: Point): number => p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
  const [u, v] = [minus(b, a), minus(c, a)];
  const normal: Point = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
  const t = dot(minus(a, from), normal) / dot(along, normal);
  return Number.isFinite(t) ? [from[0] + t * along[0], from[1] + t * along[1], from[2] + t * along[2]] : a;
}

/** The edges of the whole grid, so that one sees where a layer lies. */
function addFrame(grid: Grid, add: (actor: ReturnType<typeof vtkActor.newInstance>) => void): void {
  const corners = Array.from({ length: 8 }, (_, n) =>
    [n & 1, (n >> 1) & 1, n >> 2].map((side, i) => grid.origin[i]! + side * grid.shape[i]! * grid.spacing[i]!)
  );
  const edges = corners.flatMap((_, n) => [1, 2, 4].filter((bit) => !(n & bit)).flatMap((bit) => [2, n, n | bit]));
  const poly = vtkPolyData.newInstance();
  poly.getPoints().setData(Float32Array.from(corners.flat()), 3);
  poly.getLines().setData(Uint32Array.from(edges));
  const mapper = vtkMapper.newInstance({ scalarVisibility: false });
  mapper.setInputData(poly);
  const actor = vtkActor.newInstance();
  actor.setMapper(mapper);
  actor.getProperty().set({ color: [0.86, 0.78, 0.63], lighting: false });
  add(actor);
}
