package dev.example.preview;

import android.app.Activity;
import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Bundle;
import android.widget.Button;
import android.widget.EditText;
import android.database.sqlite.SQLiteDatabase;
import android.database.DatabaseUtils;
import android.text.InputType;
import android.widget.LinearLayout;
import android.widget.TextView;
import org.json.JSONObject;

public final class Preview extends Activity {
    private LinearLayout page;
    private Session session;

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setGravity(android.view.Gravity.CENTER_VERTICAL);
        page.setPadding(dp(28),dp(50),dp(28),dp(50));
        page.setBackgroundColor(Color.rgb(246,248,251));
        setContentView(page);
        session = (Session) getApplication();
        session.attach(this);
    }

    @Override public void onDestroy() {
        session.detach(this);
        super.onDestroy();
    }

    void fail(String reason) {
        line(0,"Stopped: " + reason,17);
    }

    private int dp(int n) { return Math.round(n * getResources().getDisplayMetrics().density); }

    private void line(int id, String value, int size) {
        TextView label = new TextView(this);
        if (id != 0) label.setId(id);
        label.setText(value);
        label.setTextSize(size);
        label.setTextColor(Color.rgb(27,44,69));
        if (size >= 24) label.setTypeface(Typeface.DEFAULT_BOLD);
        label.setPadding(0,dp(6),0,dp(12));
        page.addView(label);
    }

    private void action(int id, String label, int index) {
        Button button = new Button(this);
        button.setText(label);
        button.setId(id);
        button.setEnabled(index > 0);
        button.setAllCaps(false);
        if (index > 0) button.setOnClickListener(v -> {
            v.setEnabled(false);
            session.advance(index);
            if (index == 2 && session.repeatSelection) {
                session.repeatSelection = false;
                v.performClick();
            }
        });
        page.addView(button);
    }

    private Button option(int id, String text) {
        Button button = new Button(this);
        button.setId(id);
        button.setText(text);
        button.setAllCaps(false);
        page.addView(button);
        return button;
    }

    private EditText amount(int id,String hint) {
        EditText input = new EditText(this);
        input.setId(id);
        input.setInputType(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_SIGNED);
        input.setHint(hint);
        input.setContentDescription(hint);
        input.setShowSoftInputOnFocus(false);
        input.setTextColor(Color.rgb(27,44,69));
        input.setHintTextColor(Color.rgb(69,89,111));
        input.setMinHeight(dp(52));
        page.addView(input);
        return input;
    }

    private int read(EditText field) {
        try { return Integer.parseInt(field.getText().toString()); }
        catch (NumberFormatException invalid) { return 0; }
    }

    private void estimate(JSONObject model) {
        page.removeAllViews();
        line(0,"Rehearse a transaction",24);
        EditText quantity = amount(R.id.quantity,"Quantity");
        EditText units = amount(R.id.units,"Units");
        option(R.id.check,"Check limits").setOnClickListener(v -> {
            int q = read(quantity), u = read(units);
            boolean valid = q >= 1 && q <= 3 && u >= 1 && u <= 2;
            try (SQLiteDatabase db = openOrCreateDatabase("simulation.db",MODE_PRIVATE,null)) {
                db.execSQL("CREATE TABLE IF NOT EXISTS simulation(q INTEGER, u INTEGER)");
                long before = DatabaseUtils.queryNumEntries(db,"simulation");
                db.beginTransaction();
                long during;
                try {
                    if (valid) db.execSQL("INSERT INTO simulation VALUES(?,?)",new Object[]{q,u});
                    during = DatabaseUtils.queryNumEntries(db,"simulation");
                } finally { db.endTransaction(); }
                boolean consistent = before == 0 && during == (valid ? 1 : 0) && DatabaseUtils.queryNumEntries(db,"simulation")==0;
                page.removeAllViews();
                line(R.id.decision,valid ? "Accepted" : "Rejected",26);
                line(R.id.rollback,consistent ? "Rollback confirmed" : "Unexpected write",17);
                option(R.id.done,"Continue").setOnClickListener(btn -> render(model));
            }
        });
    }

    void render(JSONObject model) {
        page.removeAllViews();
        line(0,"BEHOLDER   /   LOCAL DEMO",13);
        switch (model.optString("screen")) {
            case "SignIn":
                line(0,"Preview lab",32);
                line(0,"Use a temporary identity and local data.",17);
                action(R.id.sign_in,"Sign in",1);
                option(R.id.estimate,"Rehearse limits").setOnClickListener(v -> estimate(model));
                break;
            case "Home":
                line(R.id.signed_in,"Signed in",28);
                line(R.id.synced,"Catalog synced",17);
                String item = model.optString("item");
                action(R.id.select_item,item.isEmpty() ? "" : "Add " + item,2);
                break;
            case "Summary":
                line(R.id.summary,model.optString("summary"),32);
                line(0,"Saved as a local draft",17);
                action(R.id.review,"Review draft",3);
                break;
            case "Preview":
                line(0,"Draft total",17);
                line(R.id.preview,model.optString("total"),36);
                action(R.id.submit,"Submit disabled",0);
                break;
        }
    }
}
