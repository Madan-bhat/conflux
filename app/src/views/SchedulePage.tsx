import { Plus } from "lucide-react";
import type { HourMode, ScheduleRule, ScheduleState } from "../types";

export function SchedulePage({
  schedule,
  onChange,
}: {
  schedule: ScheduleState;
  onChange: (next: ScheduleState) => void;
}) {
  const days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const labels: Record<HourMode, string> = { 0: "full", 1: "throttled", 2: "paused" };

  function cycle(day: number, hour: number) {
    const matrix = schedule.matrix.map((row) => [...row]) as HourMode[][];
    matrix[day][hour] = ((matrix[day][hour] + 1) % 3) as HourMode;
    onChange({ ...schedule, matrix });
  }

  function addRule() {
    const rule: ScheduleRule = {
      id: crypto.randomUUID(),
      title: "Paused hours",
      detail: "While the master schedule is on, paused hours stop running downloads and full-speed hours resume them.",
      enabled: true,
    };
    onChange({ ...schedule, rules: [...schedule.rules, rule] });
  }

  return (
    <section className="page">
      <header className="masthead">
        <div>
          <h1 className="page-title">Scheduler</h1>
          <div className="mast-sub muted">
            {schedule.master ? "Master schedule active" : "Master schedule off"} · {schedule.rules.filter((r) => r.enabled).length} rules
          </div>
        </div>
        <div className="toolbar-right">
          <div className="inline">
            <span className="muted">Master schedule</span>
            <button
              type="button"
              className={schedule.master ? "switch on" : "switch"}
              role="switch"
              aria-checked={schedule.master}
              aria-label="Master schedule"
              onClick={() => onChange({ ...schedule, master: !schedule.master })}
            >
              <i />
            </button>
          </div>
          <button type="button" className="btn btn-primary" onClick={addRule}>
            <Plus size={14} strokeWidth={2} /> New rule
          </button>
        </div>
      </header>

      <div className="page-scroll content-pad">
        <div className="panel-card-head" style={{ marginBottom: 14 }}>
          <div>
            <h2 className="section-title">Weekly bandwidth heatmap</h2>
            <p className="muted" style={{ margin: "4px 0 0", fontSize: 12 }}>
              Click any hour to cycle between Full speed, Throttled, and Paused.
            </p>
          </div>
          <div className="inline muted" style={{ gap: 14, fontSize: 12 }}>
            <span className="inline"><span className="hour-cell full" style={{ width: 12, height: 12 }} /> Full speed</span>
            <span className="inline"><span className="hour-cell throttled" style={{ width: 12, height: 12 }} /> Throttled</span>
            <span className="inline"><span className="hour-cell paused" style={{ width: 12, height: 12 }} /> Paused</span>
          </div>
        </div>

        <div className="week">
          <div className="hours">
            <div />
            {Array.from({ length: 24 }, (_, hour) => (
              <span key={hour}>{hour % 3 === 0 ? `${hour.toString().padStart(2, "0")}` : ""}</span>
            ))}
          </div>
          {days.map((day, dayIndex) => (
            <div className="day-row" key={day}>
              <span className="muted">{day}</span>
              {Array.from({ length: 24 }, (_, hour) => {
                const mode = schedule.matrix[dayIndex][hour];
                return (
                  <button
                    key={hour}
                    type="button"
                    className={`hour-cell ${labels[mode]}`}
                    aria-label={`${day} ${hour}:00 ${labels[mode]}`}
                    onClick={() => cycle(dayIndex, hour)}
                  />
                );
              })}
            </div>
          ))}
        </div>

        <div className="section-head" style={{ marginTop: 28 }}>
          <h2 className="section-title">Rules</h2>
          <span className="section-count">{schedule.rules.length}</span>
        </div>

        {schedule.rules.length === 0 && (
          <p className="muted" style={{ marginTop: 12 }}>No rules configured yet.</p>
        )}

        <div className="pref-card" style={{ marginTop: 12, display: schedule.rules.length ? "block" : "none" }}>
          {schedule.rules.map((rule) => (
            <div className="pref-row" key={rule.id}>
              <div>
                <b>{rule.title}</b>
                <small>{rule.detail}</small>
              </div>
              <button
                type="button"
                className={rule.enabled ? "switch on" : "switch"}
                role="switch"
                aria-checked={rule.enabled}
                onClick={() =>
                  onChange({
                    ...schedule,
                    rules: schedule.rules.map((item) =>
                      item.id === rule.id ? { ...item, enabled: !item.enabled } : item,
                    ),
                  })
                }
              >
                <i />
              </button>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
