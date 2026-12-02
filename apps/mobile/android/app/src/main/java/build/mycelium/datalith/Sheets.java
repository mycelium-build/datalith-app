package build.mycelium.datalith;

import android.animation.Animator;
import android.animation.AnimatorListenerAdapter;
import android.animation.ValueAnimator;
import android.app.Activity;
import android.app.Dialog;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.VelocityTracker;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.view.animation.DecelerateInterpolator;
import android.view.animation.PathInterpolator;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.ScrollView;
import android.widget.TextView;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Native sheets and the toast, drawn from the JSON Rust sends (see workspace/sheet.rs). A sheet
 * is a bottom dialog: theme surface, 16 dp top corners, a grabber, a dimmed scrim, and it follows
 * a finger dragging it down. It answers by place: a row chosen, a recent vault removed, a name
 * submitted, or dismissed.
 */
final class Sheets {
    private Sheets() {}

    /** Reports what was done with the sheet of {@code id}: see {@code sheet::Event::parse}. */
    interface Answer { void send(long id, String kind, int index, String text); }

    private static Dialog dialog;
    private static long shownId;
    /** Redraws the shown sheet from a new model: an error under the field, a row removed. */
    private static java.util.function.Consumer<JSONObject> redraw;
    /** The answer the dialog gives once it has gone, or null for a plain dismissal. */
    private static String pendingKind;
    private static int pendingIndex;

    /** The theme's colors, ARGB. */
    private static final class Palette {
        int background = 0xFFFFFFFF, foreground = 0xFF1F1F1F, muted = 0xFF6F6F6F, faint = 0x381F1F1F;
        int hairline = 0x1A1F1F1F, accent = 0xFF3F638B, danger = 0xFFB3261E, raised = 0xFFF2F2F2;
        static Palette of(JSONObject model) {
            Palette p = new Palette();
            JSONObject json = model.optJSONObject("palette");
            if (json == null) return p;
            p.background = json.optInt("background", p.background);
            p.foreground = json.optInt("foreground", p.foreground);
            p.muted = json.optInt("muted", p.muted);
            p.faint = json.optInt("faint", p.faint);
            p.hairline = json.optInt("hairline", p.hairline);
            p.accent = json.optInt("accent", p.accent);
            p.danger = json.optInt("danger", p.danger);
            p.raised = json.optInt("raised", p.raised);
            return p;
        }
    }

    static int dp(Activity activity, float value) {
        return Math.round(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value,
            activity.getResources().getDisplayMetrics()));
    }

    /** A Datalith pixel icon, its squares drawn crisp at whatever size it is given. */
    static final class PixelDrawable extends Drawable {
        private final int width, height;
        private final int[][] pixels;
        private final Paint paint = new Paint();
        private int color;

        PixelDrawable(JSONObject icon, int color) {
            width = Math.max(1, icon.optInt("width", 1));
            height = Math.max(1, icon.optInt("height", 1));
            JSONArray list = icon.optJSONArray("pixels");
            int count = list == null ? 0 : list.length();
            pixels = new int[count][];
            for (int i = 0; i < count; i++) {
                JSONArray p = list.optJSONArray(i);
                pixels[i] = p == null ? new int[5] : new int[] {p.optInt(0), p.optInt(1), p.optInt(2), p.optInt(3), p.optInt(4, 100)};
            }
            this.color = color;
            paint.setAntiAlias(false);
        }
        @Override public void draw(Canvas canvas) {
            android.graphics.Rect b = getBounds();
            float cell = (float) Math.floor(Math.min(b.width() / (float) width, b.height() / (float) height));
            if (cell < 1) cell = Math.min(b.width() / (float) width, b.height() / (float) height);
            float left = b.left + (b.width() - cell * width) / 2f, top = b.top + (b.height() - cell * height) / 2f;
            for (int[] p : pixels) {
                int alpha = Math.round(((color >>> 24) & 0xFF) * p[4] / 100f);
                paint.setColor((color & 0x00FFFFFF) | (alpha << 24));
                canvas.drawRect(left + p[0] * cell, top + p[1] * cell, left + (p[0] + p[2]) * cell, top + (p[1] + p[3]) * cell, paint);
            }
        }
        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter filter) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    static ImageView pixelView(Activity activity, JSONObject icon, int color, int sizeDp) {
        ImageView view = new ImageView(activity);
        if (icon != null) view.setImageDrawable(new PixelDrawable(icon, color));
        view.setLayoutParams(new LinearLayout.LayoutParams(dp(activity, sizeDp), dp(activity, sizeDp)));
        view.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        return view;
    }

    /**
     * The sheet's frame: it follows a finger dragging it down, from its grabber or from content
     * scrolled to the top, and leaves past a quarter of its height or on a flick.
     */
    static final class DragFrame extends FrameLayout {
        private final Runnable dismiss;
        private ScrollView scroll;
        private float startY, lastY;
        private boolean dragging;
        private VelocityTracker velocity;
        private final int slop;

        DragFrame(Activity activity, Runnable dismiss) {
            super(activity);
            this.dismiss = dismiss;
            slop = ViewConfiguration.get(activity).getScaledTouchSlop();
        }
        void follow(ScrollView scroll) { this.scroll = scroll; }

        @Override public boolean onInterceptTouchEvent(MotionEvent event) {
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    startY = lastY = event.getRawY();
                    dragging = false;
                    if (velocity != null) velocity.recycle();
                    velocity = VelocityTracker.obtain();
                    velocity.addMovement(event);
                    return false;
                case MotionEvent.ACTION_MOVE:
                    if (velocity != null) velocity.addMovement(event);
                    float dy = event.getRawY() - startY;
                    boolean atTop = scroll == null || !scroll.canScrollVertically(-1);
                    if (dy > slop && atTop) {
                        dragging = true;
                        lastY = event.getRawY();
                        return true;
                    }
                    return false;
                default:
                    return false;
            }
        }
        @Override public boolean onTouchEvent(MotionEvent event) {
            if (velocity != null) velocity.addMovement(event);
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    startY = lastY = event.getRawY();
                    return true;
                case MotionEvent.ACTION_MOVE:
                    lastY = event.getRawY();
                    setTranslationY(Math.max(0, lastY - startY));
                    return true;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    float speed = 0;
                    if (velocity != null) {
                        velocity.computeCurrentVelocity(1000);
                        speed = velocity.getYVelocity();
                        velocity.recycle();
                        velocity = null;
                    }
                    float moved = getTranslationY();
                    if (moved > getHeight() / 4f || speed > 1200) {
                        animate().translationY(getHeight()).setDuration(160)
                            .setInterpolator(new PathInterpolator(0.4f, 0f, 1f, 1f))
                            .withEndAction(dismiss).start();
                    } else {
                        animate().translationY(0).setDuration(220)
                            .setInterpolator(new DecelerateInterpolator(2f)).start();
                    }
                    dragging = false;
                    return true;
                default:
                    return dragging;
            }
        }
    }

    private static void showCalendar(Activity activity, long id, String initial, Palette palette, Answer answer) {
        java.time.LocalDate start;
        try { start = java.time.LocalDate.parse(initial); }
        catch (java.time.format.DateTimeParseException empty) { start = java.time.LocalDate.now(); }
        String[] result = {null};
        int style = android.graphics.Color.luminance(palette.background) > 0.5
            ? android.R.style.Theme_DeviceDefault_Light_Dialog_Alert : android.R.style.Theme_DeviceDefault_Dialog_Alert;
        android.app.DatePickerDialog calendar = new android.app.DatePickerDialog(activity, style,
            (picker, year, month, day) -> result[0] = java.time.LocalDate.of(year, month + 1, day).toString(),
            start.getYear(), start.getMonthValue() - 1, start.getDayOfMonth());
        if (!initial.isEmpty()) calendar.setButton(Dialog.BUTTON_NEUTRAL, "Clear date", (d, which) -> result[0] = "");
        calendar.setOnDismissListener(d -> {
            if (dialog == calendar) dialog = null;
            answer.send(id, result[0] == null ? "dismiss" : "date", -1, result[0]);
        });
        shownId = id;
        dialog = calendar;
        calendar.show();
    }

    static void present(Activity activity, String json, Answer answer) {
        activity.runOnUiThread(() -> {
            JSONObject model;
            try { model = new JSONObject(json); } catch (Exception e) { return; }
            long id = model.optLong("id");
            if (dialog != null) {
                answer.send(id, "dismiss", -1, null);
                return;
            }
            Palette palette = Palette.of(model);
            if (!model.isNull("calendar")) {
                showCalendar(activity, id, model.optString("calendar"), palette, answer);
                return;
            }
            Dialog sheet = new Dialog(activity);
            sheet.requestWindowFeature(Window.FEATURE_NO_TITLE);
            pendingKind = null;
            DragFrame frame = new DragFrame(activity, sheet::dismiss);
            GradientDrawable surface = new GradientDrawable();
            float radius = dp(activity, 16);
            surface.setCornerRadii(new float[] {radius, radius, radius, radius, 0, 0, 0, 0});
            surface.setColor(palette.background);
            frame.setBackground(surface);
            LinearLayout column = new LinearLayout(activity);
            column.setOrientation(LinearLayout.VERTICAL);
            column.setPadding(0, dp(activity, 10), 0, dp(activity, 16));
            View grabber = new View(activity);
            GradientDrawable pill = new GradientDrawable();
            pill.setCornerRadius(dp(activity, 2));
            pill.setColor(palette.faint);
            grabber.setBackground(pill);
            LinearLayout.LayoutParams grab = new LinearLayout.LayoutParams(dp(activity, 32), dp(activity, 4));
            grab.gravity = Gravity.CENTER_HORIZONTAL;
            grab.bottomMargin = dp(activity, 8);
            column.addView(grabber, grab);
            frame.addView(column, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT));
            boolean field = model.optJSONObject("field") != null;
            if (field) {
                nameContent(activity, sheet, column, model, palette, answer);
            } else {
                rowContent(activity, sheet, frame, column, model, palette, answer);
            }
            sheet.setContentView(frame);
            Window window = sheet.getWindow();
            if (window != null) {
                window.setBackgroundDrawable(new ColorDrawable(0));
                window.setGravity(Gravity.BOTTOM);
                window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                window.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
                window.setDimAmount(0.32f);
                window.setWindowAnimations(android.R.style.Animation_InputMethod);
                if (field) window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
                    | WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
                // Edge to edge: the sheet's own bottom padding keeps clear of the navigation bar.
                window.getDecorView().setOnApplyWindowInsetsListener((view, insets) -> {
                    int bottom = insets.getInsets(android.view.WindowInsets.Type.navigationBars()).bottom;
                    column.setPadding(0, dp(activity, 10), 0, dp(activity, 16) + bottom);
                    return insets;
                });
            }
            sheet.setOnDismissListener(d -> {
                if (dialog == sheet) {
                    dialog = null;
                    redraw = null;
                }
                String kind = pendingKind == null ? "dismiss" : pendingKind;
                int index = pendingKind == null ? -1 : pendingIndex;
                pendingKind = null;
                answer.send(id, kind, index, null);
            });
            dialog = sheet;
            shownId = id;
            sheet.show();
        });
    }

    private static void rowContent(Activity activity, Dialog sheet, DragFrame frame, LinearLayout column,
                                   JSONObject model, Palette palette, Answer answer) {
        long id = model.optLong("id");
        String title = model.optString("title", "");
        boolean large = model.optBoolean("large");
        if (!model.isNull("title") && !title.isEmpty()) {
            LinearLayout header = new LinearLayout(activity);
            header.setGravity(Gravity.CENTER_VERTICAL);
            header.setPadding(dp(activity, 24), dp(activity, 8), dp(activity, 24), dp(activity, 12));
            JSONObject icon = model.optJSONObject("icon");
            if (icon != null) {
                ImageView image = pixelView(activity, icon, palette.muted, 16);
                ((LinearLayout.LayoutParams) image.getLayoutParams()).rightMargin = dp(activity, 12);
                header.addView(image);
            }
            TextView name = new TextView(activity);
            name.setText(title);
            name.setTextColor(palette.foreground);
            name.setTextSize(TypedValue.COMPLEX_UNIT_SP, large ? 20 : 17);
            name.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
            name.setAccessibilityHeading(true);
            header.addView(name, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
            column.addView(header);
        }
        ScrollView scroll = new ScrollView(activity);
        LinearLayout rows = new LinearLayout(activity);
        rows.setOrientation(LinearLayout.VERTICAL);
        scroll.addView(rows);
        frame.follow(scroll);
        // A tree of folders takes the height of the screen; actions only as much as they need.
        int screen = activity.getResources().getDisplayMetrics().heightPixels;
        LinearLayout.LayoutParams fill = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
            large ? (int) (screen * 0.85f) : ViewGroup.LayoutParams.WRAP_CONTENT);
        column.addView(scroll, fill);
        java.util.function.Consumer<JSONObject> fillRows = next -> {
            rows.removeAllViews();
            JSONArray sections = next.optJSONArray("sections");
            JSONArray titles = next.optJSONArray("section_titles");
            int flat = 0;
            for (int s = 0; sections != null && s < sections.length(); s++) {
                JSONArray section = sections.optJSONArray(s);
                if (section == null || section.length() == 0) continue;
                if (rows.getChildCount() > 0) {
                    View line = new View(activity);
                    line.setBackgroundColor(palette.hairline);
                    LinearLayout.LayoutParams hair = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, Math.max(1, dp(activity, 1)));
                    hair.topMargin = hair.bottomMargin = dp(activity, 4);
                    rows.addView(line, hair);
                }
                String sectionTitle = titles == null ? "" : titles.optString(s);
                if (!sectionTitle.isEmpty()) {
                    TextView heading = new TextView(activity);
                    heading.setText(sectionTitle);
                    heading.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
                    heading.setTextColor(palette.muted);
                    heading.setPadding(dp(activity, 24), dp(activity, 8), dp(activity, 24), 0);
                    rows.addView(heading);
                }
                for (int r = 0; r < section.length(); r++, flat++) {
                    JSONObject row = section.optJSONObject(r);
                    if (row != null) rows.addView(row(activity, sheet, row, flat, id, palette, answer));
                }
            }
        };
        fillRows.accept(model);
        redraw = fillRows;
    }

    private static View row(Activity activity, Dialog sheet, JSONObject row, int index, long id,
                            Palette palette, Answer answer) {
        boolean destructive = row.optBoolean("destructive");
        boolean disabled = row.optBoolean("disabled");
        // A vault whose access went stale: quieter, but a tap still asks for it.
        boolean muted = row.optBoolean("muted");
        int color = destructive ? palette.danger : muted ? palette.muted : palette.foreground;
        LinearLayout line = new LinearLayout(activity);
        line.setGravity(Gravity.CENTER_VERTICAL);
        line.setMinimumHeight(dp(activity, 52));
        int depth = row.optInt("depth");
        line.setPaddingRelative(dp(activity, 24 + 16 * depth), dp(activity, 8), dp(activity, 24), dp(activity, 8));
        ImageView icon = pixelView(activity, row.optJSONObject("icon"), destructive ? palette.danger : palette.muted, 16);
        if (muted) icon.setAlpha(0.5f);
        ((LinearLayout.LayoutParams) icon.getLayoutParams()).setMarginEnd(dp(activity, 16));
        line.addView(icon);
        TextView label = new TextView(activity);
        String text = row.optString("label");
        label.setText(text);
        label.setTextColor(color);
        label.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        line.addView(label, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        // The marks at the end, a lock then a check: the documentation on
        // screen keeps its lock beside its check.
        JSONArray marks = row.optJSONArray("trailing");
        for (int i = 0; marks != null && i < marks.length(); i++) {
            JSONObject mark = marks.optJSONObject(i);
            if (mark == null) continue;
            ImageView view = pixelView(activity, mark.optJSONObject("icon"),
                mark.optBoolean("accent") ? palette.accent : palette.muted, 16);
            ((LinearLayout.LayoutParams) view.getLayoutParams()).setMarginStart(dp(activity, 12));
            line.addView(view);
        }
        StringBuilder spoken = new StringBuilder(text);
        if (row.optBoolean("checked")) spoken.append(", selected");
        if (row.optBoolean("locked")) spoken.append(", read only");
        if (muted) spoken.append(", access expired");
        line.setContentDescription(spoken);
        if (disabled) {
            line.setAlpha(0.38f);
            line.setEnabled(false);
            return line;
        }
        TypedValue ripple = new TypedValue();
        activity.getTheme().resolveAttribute(android.R.attr.selectableItemBackground, ripple, true);
        line.setBackgroundResource(ripple.resourceId);
        line.setClickable(true);
        line.setOnClickListener(v -> {
            if (row.optBoolean("toggle")) {
                answer.send(id, "toggle", index, null);
                return;
            }
            pendingKind = "row";
            pendingIndex = index;
            sheet.dismiss();
        });
        if (row.optBoolean("removable")) {
            line.setOnLongClickListener(v -> {
                v.performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS);
                android.widget.PopupMenu menu = new android.widget.PopupMenu(activity, v, Gravity.END);
                menu.getMenu().add("Remove");
                menu.setOnMenuItemClickListener(item -> {
                    answer.send(id, "remove", index, null);
                    return true;
                });
                menu.show();
                return true;
            });
        }
        return line;
    }

    private static void nameContent(Activity activity, Dialog sheet, LinearLayout column, JSONObject model,
                                    Palette palette, Answer answer) {
        long id = model.optLong("id");
        JSONObject field = model.optJSONObject("field");
        LinearLayout body = new LinearLayout(activity);
        body.setOrientation(LinearLayout.VERTICAL);
        body.setPadding(dp(activity, 24), dp(activity, 8), dp(activity, 24), dp(activity, 8));
        TextView heading = new TextView(activity);
        heading.setText(model.optString("title"));
        heading.setTextColor(palette.foreground);
        heading.setTextSize(TypedValue.COMPLEX_UNIT_SP, 17);
        heading.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
        heading.setAccessibilityHeading(true);
        body.addView(heading);
        EditText input = new EditText(activity);
        String value = field.optString("value");
        input.setText(value);
        input.setHint(field.optString("placeholder"));
        input.setTextColor(palette.foreground);
        input.setHintTextColor(palette.muted);
        input.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        input.setSingleLine(true);
        input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        input.setImeOptions(EditorInfo.IME_ACTION_DONE);
        input.setMinHeight(dp(activity, 48));
        input.setBackgroundTintList(android.content.res.ColorStateList.valueOf(palette.accent));
        JSONArray selection = field.optJSONArray("selection");
        int start = selection == null ? 0 : Math.min(selection.optInt(0), value.length());
        int end = selection == null ? value.length() : Math.min(selection.optInt(1), value.length());
        input.setSelection(Math.min(start, end), Math.max(start, end));
        LinearLayout.LayoutParams gap = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        gap.topMargin = dp(activity, 12);
        body.addView(input, gap);
        TextView error = new TextView(activity);
        error.setTextColor(palette.danger);
        error.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
        error.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        error.setVisibility(View.GONE);
        body.addView(error);
        input.setOnEditorActionListener((view, action, event) -> {
            boolean enter = event != null && event.getKeyCode() == android.view.KeyEvent.KEYCODE_ENTER
                && event.getAction() == android.view.KeyEvent.ACTION_DOWN;
            if (action == EditorInfo.IME_ACTION_DONE || enter) {
                answer.send(id, "submit", -1, input.getText().toString());
                return true;
            }
            return action == EditorInfo.IME_NULL;
        });
        column.addView(body);
        redraw = next -> {
            JSONObject f = next.optJSONObject("field");
            String message = f == null || f.isNull("error") ? "" : f.optString("error");
            error.setText(message);
            error.setVisibility(message.isEmpty() ? View.GONE : View.VISIBLE);
            if (!message.isEmpty()) input.performHapticFeedback(android.view.HapticFeedbackConstants.REJECT);
        };
        sheet.setOnShowListener(d -> {
            input.requestFocus();
            InputMethodManager keyboard = (InputMethodManager) activity.getSystemService(Activity.INPUT_METHOD_SERVICE);
            input.post(() -> keyboard.showSoftInput(input, InputMethodManager.SHOW_IMPLICIT));
        });
    }

    static void update(Activity activity, String json) {
        activity.runOnUiThread(() -> {
            try {
                JSONObject model = new JSONObject(json);
                if (dialog != null && redraw != null && model.optLong("id") == shownId) redraw.accept(model);
            } catch (Exception ignored) {}
        });
    }

    /** Dismisses the shown sheet, its work done: it still reports that it went. */
    static void close(Activity activity) {
        activity.runOnUiThread(() -> {
            if (dialog != null) {
                pendingKind = null;
                dialog.dismiss();
            }
        });
    }

    // The toast: a capsule above the bars, in a window of its own so it takes touches over the
    // GPUI surface. One at a time; a new one cross-fades over the last. It rises with a little
    // spring, leaves after five seconds or a swipe down, and TalkBack reads it.
    private static PopupWindow toast;
    private static final android.os.Handler HANDLER = new android.os.Handler(android.os.Looper.getMainLooper());
    private static Runnable expire;

    static void toast(Activity activity, String json, java.util.function.LongConsumer action) {
        activity.runOnUiThread(() -> {
            JSONObject model;
            try { model = new JSONObject(json); } catch (Exception e) { return; }
            Palette palette = Palette.of(model);
            long id = model.optLong("id");
            float density = activity.getResources().getDisplayMetrics().density;
            float scale = activity.getResources().getConfiguration().fontScale;
            LinearLayout capsule = new LinearLayout(activity);
            boolean stacked = scale >= 1.5f;
            capsule.setOrientation(stacked ? LinearLayout.VERTICAL : LinearLayout.HORIZONTAL);
            capsule.setGravity(stacked ? Gravity.END : Gravity.CENTER_VERTICAL);
            capsule.setMinimumHeight(dp(activity, 52));
            capsule.setPadding(dp(activity, 20), dp(activity, 6), dp(activity, 8), dp(activity, 6));
            GradientDrawable shape = new GradientDrawable();
            shape.setCornerRadius(dp(activity, 26));
            shape.setColor(palette.raised);
            shape.setStroke(Math.max(1, dp(activity, 1)), palette.hairline);
            capsule.setBackground(shape);
            capsule.setElevation(dp(activity, 6));
            TextView message = new TextView(activity);
            message.setText(model.optString("message"));
            message.setTextColor(palette.foreground);
            message.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
            capsule.addView(message, stacked
                ? new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                : new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
            String label = model.isNull("action") ? "" : model.optString("action");
            PopupWindow popup = new PopupWindow(activity);
            if (!label.isEmpty()) {
                TextView undo = new TextView(activity);
                undo.setText(label);
                undo.setTextColor(palette.accent);
                undo.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
                undo.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
                undo.setGravity(Gravity.CENTER);
                undo.setMinHeight(dp(activity, 48));
                undo.setMinWidth(dp(activity, 64));
                undo.setPadding(dp(activity, 12), 0, dp(activity, 12), 0);
                TypedValue ripple = new TypedValue();
                activity.getTheme().resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, ripple, true);
                undo.setBackgroundResource(ripple.resourceId);
                undo.setOnClickListener(v -> {
                    action.accept(id);
                    leave(popup, capsule, 0);
                });
                capsule.addView(undo, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));
            }
            FrameLayout holder = new FrameLayout(activity);
            int margin = dp(activity, 16);
            holder.setPadding(margin, dp(activity, 12), margin, dp(activity, 12));
            holder.setClipToPadding(false);
            holder.addView(capsule);
            int width = Math.min(activity.getWindow().getDecorView().getWidth(), dp(activity, 552));
            popup.setContentView(holder);
            popup.setWidth(width > 0 ? width : ViewGroup.LayoutParams.MATCH_PARENT);
            popup.setHeight(ViewGroup.LayoutParams.WRAP_CONTENT);
            popup.setBackgroundDrawable(new ColorDrawable(0));
            popup.setFocusable(false);
            popup.setOutsideTouchable(false);
            popup.setTouchable(true);
            popup.setClippingEnabled(false);
            popup.setAnimationStyle(0);
            View decor = activity.getWindow().getDecorView();
            android.view.WindowInsets insets = decor.getRootWindowInsets();
            int system = insets == null ? 0 : insets.getInsets(android.view.WindowInsets.Type.navigationBars()
                | android.view.WindowInsets.Type.ime()).bottom;
            int bottom = Math.round((float) model.optDouble("bottom", 0) * density) + system - dp(activity, 8);
            PopupWindow previous = toast;
            toast = popup;
            if (expire != null) HANDLER.removeCallbacks(expire);
            popup.showAtLocation(decor, Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL, 0, Math.max(0, bottom));
            capsule.announceForAccessibility(model.optString("message"));
            if (previous != null && previous.isShowing()) {
                View old = previous.getContentView();
                old.animate().alpha(0).setDuration(180).withEndAction(previous::dismiss).start();
                capsule.setAlpha(0);
                capsule.animate().alpha(1).setDuration(180).start();
            } else {
                capsule.setAlpha(0);
                capsule.setTranslationY(dp(activity, 72));
                capsule.animate().alpha(1).translationY(0).setDuration(380)
                    .setInterpolator(new android.view.animation.OvershootInterpolator(0.9f)).start();
            }
            capsule.setOnTouchListener(new View.OnTouchListener() {
                float start;
                VelocityTracker velocity;
                @Override public boolean onTouch(View view, MotionEvent event) {
                    switch (event.getActionMasked()) {
                        case MotionEvent.ACTION_DOWN:
                            start = event.getRawY();
                            velocity = VelocityTracker.obtain();
                            velocity.addMovement(event);
                            if (expire != null) HANDLER.removeCallbacks(expire);
                            return true;
                        case MotionEvent.ACTION_MOVE:
                            if (velocity != null) velocity.addMovement(event);
                            view.setTranslationY(Math.max(0, event.getRawY() - start));
                            return true;
                        case MotionEvent.ACTION_UP:
                        case MotionEvent.ACTION_CANCEL:
                            float speed = 0;
                            if (velocity != null) {
                                velocity.addMovement(event);
                                velocity.computeCurrentVelocity(1000);
                                speed = velocity.getYVelocity();
                                velocity.recycle();
                                velocity = null;
                            }
                            if (view.getTranslationY() > dp(activity, 24) || speed > 800) {
                                leave(popup, capsule, speed);
                            } else {
                                view.animate().translationY(0).setDuration(220).start();
                                schedule(activity, popup, capsule);
                            }
                            return true;
                        default:
                            return false;
                    }
                }
            });
            schedule(activity, popup, capsule);
        });
    }

    private static void schedule(Activity activity, PopupWindow popup, View capsule) {
        android.view.accessibility.AccessibilityManager a11y = (android.view.accessibility.AccessibilityManager)
            activity.getSystemService(Activity.ACCESSIBILITY_SERVICE);
        long time = a11y != null && a11y.isTouchExplorationEnabled() ? 10000 : 5000;
        if (expire != null) HANDLER.removeCallbacks(expire);
        expire = () -> leave(popup, capsule, 0);
        HANDLER.postDelayed(expire, time);
    }

    private static void leave(PopupWindow popup, View capsule, float speed) {
        if (toast == popup) toast = null;
        long duration = speed > 0 ? 140 : 200;
        capsule.animate().translationY(capsule.getHeight() + capsule.getTranslationY() + 40).alpha(0)
            .setDuration(duration).setInterpolator(new PathInterpolator(0.4f, 0f, 1f, 1f))
            .withEndAction(() -> { if (popup.isShowing()) popup.dismiss(); }).start();
    }
}
