package build.mycelium.datalith

import android.content.Context
import android.opengl.GLES20.*
import android.opengl.GLSurfaceView
import androidx.compose.ui.graphics.Color
import build.mycelium.datalith.core.GraphModel
import java.nio.ByteBuffer
import java.nio.ByteOrder
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10

internal class GraphLayer(context: Context, model: GraphModel, colors: Colors, scale: Float) {
    private val plot = Plot(model, colors, scale)

    val view = GLSurfaceView(context).apply {
        setEGLContextClientVersion(3)
        setRenderer(plot)
        renderMode = GLSurfaceView.RENDERMODE_WHEN_DIRTY
    }

    fun show(frame: Picture) {
        plot.picture = frame
        view.requestRender()
    }
}

private fun buffer(count: Int) = ByteBuffer.allocateDirect(count * 4).order(ByteOrder.nativeOrder())

private class Plot(val model: GraphModel, val colors: Colors, val scale: Float) : GLSurfaceView.Renderer {
    @Volatile var picture: Picture? = null
    private var width = 0
    private var height = 0
    private var program = 0
    private val positions = buffer(model.nodes.size * 2).asFloatBuffer()
    private val lines = buffer(model.edges.size * 2).asIntBuffer().apply {
        for (edge in model.edges) put(edge.source.toInt()).put(edge.target.toInt())
        rewind()
    }
    private val styles = buffer(model.nodes.size * 4).asFloatBuffer().apply {
        for (node in model.nodes) {
            val ink = node.color?.let(::rgba) ?: if (node.orphan) colors.textMuted else colors.accent
            put(ink.red).put(ink.green).put(ink.blue).put(node.displayRadius)
        }
        rewind()
    }

    override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
        program = glCreateProgram()
        attach(GL_VERTEX_SHADER, vertex)
        attach(GL_FRAGMENT_SHADER, fragment)
        glLinkProgram(program)
        glUseProgram(program)
        glEnable(GL_BLEND)
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA)
        with(colors.surface) { glClearColor(red, green, blue, 1f) }
    }

    private fun attach(type: Int, code: String) {
        val shader = glCreateShader(type)
        glShaderSource(shader, code)
        glCompileShader(shader)
        glAttachShader(program, shader)
        glDeleteShader(shader)
    }

    override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
        this.width = width
        this.height = height
        glViewport(0, 0, width, height)
    }

    private fun uniform(name: String) = glGetUniformLocation(program, name)

    override fun onDrawFrame(gl: GL10?) {
        glClear(GL_COLOR_BUFFER_BIT)
        val frame = picture ?: return
        val camera = frame.camera
        positions.rewind()
        positions.put(frame.points)
        positions.rewind()
        glUniform4f(uniform("lens"), camera.panX, camera.panY, camera.zoom, scale)
        glUniform2f(uniform("viewport"), 2f * scale / width, -2f * scale / height)
        glEnableVertexAttribArray(0)
        glEnableVertexAttribArray(1)
        glVertexAttribPointer(0, 2, GL_FLOAT, false, 0, positions)
        glVertexAttribPointer(1, 4, GL_FLOAT, false, 0, styles)
        edgeInk(GraphStyle.links(colors, model, camera.zoom))
        glUniform1i(uniform("isNode"), 0)
        glLineWidth(maxOf(1f, (model.edgeWidth ?: GraphStyle.thin) * scale))
        glDrawElements(GL_LINES, lines.capacity(), GL_UNSIGNED_INT, lines)
        glUniform1i(uniform("isNode"), 1)
        glDrawArrays(GL_POINTS, 0, model.nodes.size)
    }

    private fun edgeInk(color: Color) {
        glUniform4f(uniform("edge"), color.red, color.green, color.blue, color.alpha)
    }
}

private const val vertex = """#version 300 es
layout(location=0) in vec2 point;
layout(location=1) in vec4 style;
uniform vec4 lens;
uniform vec2 viewport;
out vec3 rgb;
out float diameter;
void main(){
    gl_Position = vec4((point * lens.z + lens.xy) * viewport, 0., 1.);
    rgb = style.rgb;
    diameter = max(1.5, style.w * sqrt(lens.z) * 2.) * lens.w + 1.;
    gl_PointSize = diameter;
}
"""

private const val fragment = """#version 300 es
precision highp float;
uniform bool isNode;
uniform vec4 edge;
in vec3 rgb;
in float diameter;
out vec4 ink;
void main(){
    float coverage = clamp((0.5 - distance(gl_PointCoord, vec2(0.5))) * diameter, 0., 1.);
    ink = isNode ? vec4(rgb, coverage) : edge;
}
"""
