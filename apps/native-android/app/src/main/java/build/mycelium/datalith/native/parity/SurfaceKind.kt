package build.mycelium.datalith.native.parity

import build.mycelium.datalith.core.SurfaceKind

// The registry of SurfaceKind (architecture §12.7): how an Item is drawn on each kind of surface.
// Exhaustive on purpose: a new kind fails this build until it is drawn here.

/**
 * Bar glyphs keep a fixed size, as system bar buttons do; every other surface is content, whose
 * icons follow the system text size. The same rule as iOS's registry.
 */
val SurfaceKind.glyphFollowsText: Boolean
    get() = when (this) {
        SurfaceKind.BAR -> false
        SurfaceKind.ACTION_LIST, SurfaceKind.FORM, SurfaceKind.SETTINGS_PAGE -> true
    }

/** A bar shows the glyph alone (its label is the content description); rows show both. */
val SurfaceKind.showsLabel: Boolean
    get() = when (this) {
        SurfaceKind.BAR -> false
        SurfaceKind.ACTION_LIST, SurfaceKind.FORM, SurfaceKind.SETTINGS_PAGE -> true
    }
