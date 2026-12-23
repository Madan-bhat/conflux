import { useState } from "react";
import type { Prefs } from "../types";

export function SettingsPage({
  prefs,
  onChange,
  onBrowse,
}: {
  prefs: Prefs;
  onChange: (next: Prefs) => void;
  onBrowse: () => void;
}) {
  const [saved, setSaved] = useState("Saved on this machine");

  function update(next: Prefs) {
    onChange(next);
    setSaved("Saved");
  }

  return (
    <section className="page">
      <div className="page-scroll content-pad">
        <div className="settings-shell">
          <header className="settings-head">
            <div>
              <h1 className="page-title">Settings</h1>
              <p className="mast-sub muted">
                Configure default folders, multi-network bonding, and transfer behavior.
              </p>
            </div>
            <div className="inline" style={{ gap: 12 }}>
              <span className="mono faint" style={{ fontSize: 11 }}>{saved}</span>
              <button
                type="button"
                className="btn btn-quiet"
                onClick={() =>
                  update({ dest: prefs.dest, connections: 16, allowMetered: true, monochromeMap: true })
                }
              >
                Restore defaults
              </button>
            </div>
          </header>

          <div className="pref-groups">
            <section className="pref-group">
              <h2 className="section-title">General</h2>
              <div className="pref-card">
                <div className="pref-row">
                  <div className="pref-copy">
                    <b>Default download folder</b>
                    <small className="mono">{prefs.dest || "Not set"}</small>
                  </div>
                  <button type="button" className="btn btn-quiet" onClick={onBrowse}>
                    Change…
                  </button>
                </div>

                <div className="pref-row">
                  <div className="pref-copy">
                    <b>Workers per transfer</b>
                    <small>Parallel byte-range connections distributed across selected networks</small>
                  </div>
                  <input
                    className="field"
                    type="number"
                    min={1}
                    max={32}
                    value={prefs.connections}
                    aria-label="Workers per transfer"
                    onChange={(e) => {
                      const value = Number(e.target.value);
                      if (!Number.isFinite(value)) return;
                      update({ ...prefs, connections: Math.min(32, Math.max(1, Math.round(value))) });
                    }}
                  />
                </div>
              </div>
            </section>

            <section className="pref-group">
              <h2 className="section-title">Multi-Network &amp; Visualisation</h2>
              <div className="pref-card">
                <div className="pref-row">
                  <div className="pref-copy">
                    <b>Allow phone tethering</b>
                    <small>Permit metered USB or hotspot interfaces on new downloads</small>
                  </div>
                  <div className="inline">
                    <span className={prefs.allowMetered ? "switch-state on" : "switch-state"}>
                      {prefs.allowMetered ? "On" : "Off"}
                    </span>
                    <button
                      type="button"
                      className={prefs.allowMetered ? "switch on" : "switch"}
                      role="switch"
                      aria-checked={prefs.allowMetered}
                      aria-label="Allow phone tethering"
                      onClick={() => update({ ...prefs, allowMetered: !prefs.allowMetered })}
                    >
                      <i />
                    </button>
                  </div>
                </div>

                <div className="pref-row">
                  <div className="pref-copy">
                    <b>Monochrome chunk matrix</b>
                    <small>Render completed chunks in muted grey with a crisp white flash on completion</small>
                  </div>
                  <div className="inline">
                    <span className={prefs.monochromeMap ? "switch-state on" : "switch-state"}>
                      {prefs.monochromeMap ? "On" : "Off"}
                    </span>
                    <button
                      type="button"
                      className={prefs.monochromeMap ? "switch on" : "switch"}
                      role="switch"
                      aria-checked={prefs.monochromeMap}
                      aria-label="Monochrome chunk matrix"
                      onClick={() => update({ ...prefs, monochromeMap: !prefs.monochromeMap })}
                    >
                      <i />
                    </button>
                  </div>
                </div>
              </div>
            </section>
          </div>
        </div>
      </div>
    </section>
  );
}
