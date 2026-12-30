import Metal
import UIKit

private let graphShaders = """
#include <metal_stdlib>
using namespace metal;

struct Frame {
  float4 camera; // center.xy, zoom, pixels per point
  float4 viewport; // clip scale.xy, opening, light fraction
  float4 line, outgoing, incoming, both;
  float4 stroke; // normal and three highlighted widths
  float density;
  uint source;
  float2 origin;
};
struct Dot {
  float4 color, border, highlight, highlightBorder;
  float size, width, delay, hover, highlightWidth;
};

float4 clip(float2 p, constant Frame &f) {
  return float4(p * f.viewport.xy + float2(-1, 1), 0, 1);
}
float radius(Dot d, constant Frame &f, float focus) {
  return max(0.75f, d.size * sqrt(f.camera.z) * mix(1.f, d.hover, focus));
}
float2 light(float4 pair, constant Frame &f) { return mix(pair.xy, pair.zw, f.viewport.w); }

struct LineOut {
  float4 position [[position]];
  float4 color;
  float distance, halfWidth;
};

// Native line primitives have a fixed pixel width. Expand each indexed segment
// into a strip so subpixel strokes, custom widths and arrowheads share one pass.
vertex LineOut graphLine(uint corner [[vertex_id]], uint instance [[instance_id]],
    constant Frame &f [[buffer(0)]], device const float2 *points [[buffer(1)]],
    device const Dot *dots [[buffer(2)]], device const float4 *lights [[buffer(3)]],
    device const uint4 *segments [[buffer(4)]], device const float4 *nodes [[buffer(5)]]) {
  uint4 s = segments[instance];
  float2 a = (points[s.x]-f.origin) * f.camera.z + f.camera.xy;
  float2 b = (points[s.y]-f.origin) * f.camera.z + f.camera.xy;
  float2 v = (b-a) / max(length(b-a), 0.0001f);
  float2 n(-v.y, v.x);
  uint side = s.w & 3;
  if (side) {
    b -= v * radius(dots[s.y], f, light(nodes[s.y], f).y);
    a = b - 6.f*v + (side == 1 ? 3.f : -3.f)*n;
    v = normalize(b-a);
    n = float2(-v.y,v.x);
  }
  float2 l = light(lights[s.z], f);
  bool outgoing = s.x == f.source;
  bool both = s.w & 4;
  float4 accent = both ? f.both : (outgoing ? f.outgoing : f.incoming);
  float width = both ? f.stroke.w : (outgoing ? f.stroke.y : f.stroke.z);
  float4 color = mix(f.line, accent, l.y);
  color.a *= l.x * f.viewport.z * mix(f.density, 1.f, l.y);
  float h = mix(f.stroke.x, width, l.y) * f.camera.w * 0.5f;
  float d = (corner & 1 ? 1.f : -1.f) * (h + 0.5f);
  float2 p = (corner & 2 ? b : a) + n * d / f.camera.w;
  return {clip(p, f), color, d, h};
}
fragment float4 lineInk(LineOut in [[stage_in]]) {
  float coverage = saturate(in.halfWidth + 0.5f - abs(in.distance));
  return float4(in.color.rgb, in.color.a * min(coverage, 2.f*in.halfWidth));
}

struct PointOut {
  float4 position [[position]];
  float pixels [[point_size]];
  float4 color, border;
  float2 radii;
  float opacity;
};
vertex PointOut graphDot(uint id [[vertex_id]], constant Frame &f [[buffer(0)]],
    device const float2 *points [[buffer(1)]], device const Dot *dots [[buffer(2)]],
    device const float4 *lights [[buffer(3)]]) {
  Dot d = dots[id];
  float2 l = light(lights[id], f);
  float r = radius(d, f, l.y) * f.camera.w;
  float halfBorder = mix(d.width, d.highlightWidth, l.y) * f.camera.w * 0.5f;
  float outer = r + halfBorder;
  float opening = saturate((f.viewport.z - d.delay) / (1.f - d.delay));
  return {clip((points[id]-f.origin) * f.camera.z + f.camera.xy, f), outer*2.f + 1.f,
    mix(d.color, d.highlight, l.y), mix(d.border, d.highlightBorder, l.y), float2(r-halfBorder, outer), opening*l.x};
}
fragment float4 dotInk(PointOut in [[stage_in]], float2 uv [[point_coord]]) {
  float d = length(uv - 0.5f) * (in.radii.y*2.f + 1.f);
  float4 color = in.color;
  if (in.radii.x < in.radii.y) color = mix(color, in.border, saturate(d-in.radii.x+0.5f));
  color.a *= saturate(in.radii.y + 0.5f - d) * in.opacity;
  return color;
}
"""

private struct GraphPipelines {
  static let shared = GraphPipelines()
  let device: MTLDevice
  let queue: MTLCommandQueue
  let dots: MTLRenderPipelineState
  let lines: MTLRenderPipelineState

  init?() {
    guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue() else { return nil }
    self.device = device
    self.queue = queue
    do {
      let library = try device.makeLibrary(source: graphShaders, options: nil)
      func pipeline(_ vertex: String, _ fragment: String) throws -> MTLRenderPipelineState {
        let desc = MTLRenderPipelineDescriptor()
        desc.vertexFunction = library.makeFunction(name: vertex)
        desc.fragmentFunction = library.makeFunction(name: fragment)
        let color = desc.colorAttachments[0]!
        color.pixelFormat = .bgra8Unorm
        color.isBlendingEnabled = true
        color.sourceRGBBlendFactor = .sourceAlpha
        color.destinationRGBBlendFactor = .oneMinusSourceAlpha
        color.destinationAlphaBlendFactor = .oneMinusSourceAlpha
        return try device.makeRenderPipelineState(descriptor: desc)
      }
      dots = try pipeline("graphDot", "dotInk")
      lines = try pipeline("graphLine", "lineInk")
    } catch {
      NSLog("Graph Metal: %@", String(describing: error))
      return nil
    }
  }
}

final class GraphMetal {
  private let pipeline: GraphPipelines
  let layer = CAMetalLayer()
  private let corners: MTLBuffer
  private let segments: MTLBuffer?
  private let count: Int
  private var dots: MTLBuffer?
  private var nodes: MTLBuffer?
  private var edges: MTLBuffer?
  private let buffers: [MTLBuffer]
  private let available = DispatchSemaphore(value: 3)
  private var slot = 0

  static func prepare(ready: (@MainActor @Sendable () -> Void)? = nil) {
    DispatchQueue.global(qos: .userInitiated).async {
      _ = GraphPipelines.shared
      if let ready { DispatchQueue.main.async { ready() } }
    }
  }

  init?(_ model: GraphModel) {
    guard let pipeline = GraphPipelines.shared, !model.nodes.isEmpty else { return nil }
    self.pipeline = pipeline
    let device = pipeline.device
    layer.device = device
    layer.isOpaque = false
    layer.pixelFormat = .bgra8Unorm
    let indices: [UInt16] = [0, 1, 2, 2, 1, 3]
    guard let corners = device.makeBuffer(bytes: indices, length: 12) else { return nil }
    self.corners = corners
    var lines: [SIMD4<UInt32>] = []
    for (i, edge) in model.edges.enumerated() {
      let a = edge.source, b = edge.target, id = UInt32(i)
      let flags: UInt32 = edge.reciprocal ? 4 : 0
      lines.append(SIMD4(a, b, id, flags))
      if model.arrow {
        for side in UInt32(1)...2 {
          lines.append(SIMD4(a, b, id, flags | side))
          if edge.reciprocal { lines.append(SIMD4(b, a, id, flags | side)) }
        }
      }
    }
    count = lines.count
    segments = device.graphBuffer(lines)
    buffers = (0..<3).compactMap { _ in
      device.makeBuffer(length: model.nodes.count * MemoryLayout<GraphPoint>.stride, options: .storageModeShared)
    }
    guard buffers.count == 3, count == 0 || segments != nil else { return nil }
  }

  func style(_ style: GraphStyle) { dots = pipeline.device.graphBuffer(style.dots) }

  func light(_ light: GraphLight) {
    nodes = pipeline.device.graphBuffer(light.nodes)
    edges = pipeline.device.graphBuffer(light.edges)
  }

  private struct Frame {
    let camera, viewport, line, outgoing, incoming, both, stroke: GraphRGBA
    let density: Float
    let source: UInt32
    let origin: GraphPoint
  }

  func draw(_ positions: [GraphPoint], camera: GraphViewpoint, style: GraphStyle,
            opening: Float, light: GraphLight, density: Float) -> Bool {
    guard let dots, let nodes, count == 0 || edges != nil, available.wait(timeout: .now()) == .success else { return false }
    let gate = available
    guard let command = pipeline.queue.makeCommandBuffer(), let drawable = layer.nextDrawable() else {
      gate.signal()
      return false
    }
    let pass = MTLRenderPassDescriptor()
    pass.colorAttachments[0].texture = drawable.texture
    pass.colorAttachments[0].loadAction = .clear
    pass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 0)
    pass.colorAttachments[0].storeAction = .store
    guard let encoder = command.makeRenderCommandEncoder(descriptor: pass) else { gate.signal(); return false }
    let buffer = buffers[slot]
    slot = (slot + 1) % buffers.count
    positions.withUnsafeBytes { buffer.contents().copyMemory(from: $0.baseAddress!, byteCount: $0.count) }
    var frame = Frame(camera: GraphRGBA(camera.center.x, camera.center.y, camera.zoom, Float(layer.contentsScale)),
      viewport: GraphRGBA(2 / Float(layer.bounds.width), -2 / Float(layer.bounds.height), opening, light.fraction),
      line: style.edge, outgoing: style.outgoing.color, incoming: style.incoming.color, both: style.both.color,
      stroke: GraphRGBA(style.width, style.outgoing.width, style.incoming.width, style.both.width),
      density: density, source: light.lastFocus ?? .max, origin: camera.origin)
    encoder.setVertexBytes(&frame, length: MemoryLayout<Frame>.stride, index: 0)
    encoder.setVertexBuffer(buffer, offset: 0, index: 1)
    encoder.setVertexBuffer(dots, offset: 0, index: 2)
    if count > 0 {
      encoder.setRenderPipelineState(pipeline.lines)
      encoder.setVertexBuffer(edges, offset: 0, index: 3)
      encoder.setVertexBuffer(segments, offset: 0, index: 4)
      encoder.setVertexBuffer(nodes, offset: 0, index: 5)
      encoder.drawIndexedPrimitives(type: .triangle, indexCount: 6, indexType: .uint16,
        indexBuffer: corners, indexBufferOffset: 0, instanceCount: count)
    }
    encoder.setRenderPipelineState(pipeline.dots)
    encoder.setVertexBuffer(nodes, offset: 0, index: 3)
    encoder.drawPrimitives(type: .point, vertexStart: 0, vertexCount: positions.count)
    encoder.endEncoding()
    command.addCompletedHandler { _ in gate.signal() }
    command.present(drawable)
    command.commit()
    return true
  }
}

private extension MTLDevice {
  func graphBuffer<T>(_ values: [T]) -> MTLBuffer? {
    guard !values.isEmpty else { return nil }
    return values.withUnsafeBytes { makeBuffer(bytes: $0.baseAddress!, length: $0.count, options: .storageModeShared) }
  }
}
