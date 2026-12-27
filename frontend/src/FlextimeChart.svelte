<script>
  import { t, absenceKindLabel, formatHours, fmtDecimal } from "./i18n.js";
  import { settings, absenceCategories } from "./stores.js";
  import { appTodayIsoDate, fmtDateShort, fmtDateWeekday } from "./format.js";
  import {
    HOLIDAY_COLOR,
    WEEKEND_COLOR,
    MASKED_ABSENCE_COLOR,
  } from "./colors.js";

  /**
   * @typedef {{date: string, actual_min: number, target_min: number,
   *   adjustment_min: number, diff_min: number, cumulative_min: number,
   *   absence: string|null, holiday: string|null}} FlextimeDay
   */

  /** @type {FlextimeDay[]} */
  export let data = [];

  // Closing-balance cutoff (end of the user's last fully approved week), the
  // same date shown above the chart as "As of {date}". Only the balance line
  // stops here — a day after it still gets its absence/holiday/weekend band
  // and x-axis label, because a band reflects a real approved fact (e.g. a
  // sick day that was auto-approved before its week's ledger closed), not a
  // ledger contribution. Hiding those days entirely broke any report whose
  // queried range reaches past the cutoff (e.g. a team lead picking a custom
  // range around a colleague's still-open week) — see FlextimeChart.test.js
  // and the "team lead reads another person's report" e2e spec.
  export let asOf = null;

  // Index of the last data point up to and including today (local date).
  // Bounds bands, the x-axis, and hover — every day actually in view,
  // regardless of whether its ledger contribution has settled yet.
  $: todayStr = appTodayIsoDate($settings?.timezone);
  $: lastVisibleIdx = (() => {
    let lastVisibleIndex = data.length - 1;
    while (lastVisibleIndex >= 0 && data[lastVisibleIndex].date > todayStr)
      lastVisibleIndex--;
    return lastVisibleIndex;
  })();

  // Last index whose balance is meaningful: additionally capped at `asOf`
  // (see build_flextime_for_user — every day after it contributes nothing to
  // the ledger). Only the line and area fill use this; plotting them further
  // would tease a flat tail past the stated balance.
  $: lastActualIdx = (() => {
    let i = lastVisibleIdx;
    while (i >= 0 && asOf && data[i].date > asOf) i--;
    return i;
  })();

  // SVG layout constants
  const chartHeight = 230;
  const marginLeft = 54,
    marginRight = 16,
    marginTop = 16,
    marginBottom = 46;

  let containerW = 640;
  $: plotWidth = Math.max(1, containerW - marginLeft - marginRight);
  // plotHeight is constant since chartHeight/margins are all compile-time consts
  const plotHeight = Math.max(1, chartHeight - marginTop - marginBottom);

  // Unique id to avoid clip-path collisions when multiple instances exist
  const chartInstanceId = Math.random().toString(36).slice(2, 8);

  // Value extents (always include 0)
  $: dataMin = data.reduce(
    (minimumMinutes, day) => Math.min(minimumMinutes, day.cumulative_min),
    0,
  );
  $: dataMax = data.reduce(
    (maximumMinutes, day) => Math.max(maximumMinutes, day.cumulative_min),
    0,
  );
  $: rawRange = Math.max(dataMax - dataMin, 60); // at least 1h

  // Display range with padding. When all values are non-negative, the Y-axis
  // starts at 0 so the zero line sits exactly at the bottom. When negative
  // values exist, add 10% bottom padding so the lowest point is visible.
  $: dispMin = dataMin >= 0 ? 0 : dataMin - rawRange * 0.1;
  $: dispMax = dataMax + rawRange * 0.1;
  $: dispRange = dispMax - dispMin;

  // Coordinate transforms
  $: xOf = (pointIndex) =>
    marginLeft +
    (data.length > 1
      ? (pointIndex / (data.length - 1)) * plotWidth
      : plotWidth / 2);
  $: yOf = (minuteValue) =>
    marginTop + plotHeight - ((minuteValue - dispMin) / dispRange) * plotHeight;
  $: zeroY = yOf(0);

  // Pre-compute point coordinates
  $: pts = data.map((day, pointIndex) => ({
    x: xOf(pointIndex),
    y: yOf(day.cumulative_min),
  }));

  // zeroY clamped to the plot area for clip-path rects.
  // Without clamping, when all values are same-sign the zero line falls outside
  // the plot and the area fill bleeds through the x-axis into the label area.
  $: clampedZeroY = Math.min(
    marginTop + plotHeight,
    Math.max(marginTop, zeroY),
  );

  // Points subset: only up to today (for line and area)
  $: actualPts = lastActualIdx >= 0 ? pts.slice(0, lastActualIdx + 1) : [];

  // SVG path strings (only drawn up to today).
  // Step-after curve: each day's balance is held horizontally until the next
  // day's x-coordinate, then jumps vertically to that day's balance. This
  // avoids the visual artifact of a diagonal line rising across a non-working
  // day (e.g. a Sunday) toward the next working day's higher balance.
  $: linePath =
    actualPts.length < 2
      ? ""
      : (() => {
          let path = `M${actualPts[0].x.toFixed(1)},${actualPts[0].y.toFixed(1)}`;
          for (let i = 1; i < actualPts.length; i++) {
            const prevY = actualPts[i - 1].y.toFixed(1);
            const curX = actualPts[i].x.toFixed(1);
            const curY = actualPts[i].y.toFixed(1);
            path += ` L${curX},${prevY} L${curX},${curY}`;
          }
          return path;
        })();

  $: areaPath =
    actualPts.length < 2
      ? ""
      : (() => {
          const firstPoint = actualPts[0];
          const lastPoint = actualPts[actualPts.length - 1];
          const zeroLineY = zeroY.toFixed(1);
          let path = `M${firstPoint.x.toFixed(1)},${zeroLineY}`;
          path += ` L${firstPoint.x.toFixed(1)},${firstPoint.y.toFixed(1)}`;
          for (let i = 1; i < actualPts.length; i++) {
            const prevY = actualPts[i - 1].y.toFixed(1);
            const curX = actualPts[i].x.toFixed(1);
            const curY = actualPts[i].y.toFixed(1);
            path += ` L${curX},${prevY} L${curX},${curY}`;
          }
          path += ` L${lastPoint.x.toFixed(1)},${zeroLineY} Z`;
          return path;
        })();

  // Y-axis ticks
  $: yTicks = (() => {
    const rangeH = rawRange / 60;
    const step = rangeH / 5;
    const niceStepHours =
      [0.25, 0.5, 1, 2, 4, 8, 12, 24].find((stepHours) => stepHours >= step) ||
      24;
    const niceStepMinutes = niceStepHours * 60;
    // Start at first multiple of niceStepMinutes >= dataMin
    const start = Math.ceil(dataMin / niceStepMinutes) * niceStepMinutes;
    const ticks = [];
    for (
      let tickMinutes = start;
      tickMinutes <= dataMax + niceStepMinutes * 0.01;
      tickMinutes += niceStepMinutes
    ) {
      ticks.push(tickMinutes);
    }
    if (!ticks.includes(0)) ticks.push(0);
    return ticks.sort((a, b) => a - b);
  })();

  // X-axis tick indices (~8 labels)
  $: xTickStep = Math.max(1, Math.ceil(data.length / 8));
  $: xTicks = data.reduce((tickIndexes, _day, pointIndex) => {
    if (pointIndex % xTickStep === 0) tickIndexes.push(pointIndex);
    return tickIndexes;
  }, /** @type {number[]} */ ([]));

  // Bar pixel width (for absence/holiday/weekend bands)
  $: barWidth = data.length > 1 ? plotWidth / (data.length - 1) : plotWidth;

  // Group consecutive days with the same band color into runs.
  // Each run is rendered as a single rect spanning from the first to the last point,
  // so multi-day spans (e.g. Sat+Sun) align exactly with their data points.
  //
  // `absCatBySlug` is passed down explicitly rather than read inside
  // `dayBandColor`. Svelte orders reactive statements by the reactive values
  // they name directly, and it cannot look inside a plain function call — so a
  // lookup read only in there would neither be ready on the first run nor
  // retrigger these runs when the category list arrives.
  $: bandRuns = (() => {
    const runs = [];
    let i = 0;
    while (i <= lastVisibleIdx) {
      const color = dayBandColor(data[i], absCatBySlug);
      if (!color) {
        i++;
        continue;
      }
      let j = i;
      while (
        j + 1 <= lastVisibleIdx &&
        dayBandColor(data[j + 1], absCatBySlug) === color
      )
        j++;
      runs.push({ firstIdx: i, lastIdx: j, color });
      i = j + 1;
    }
    return runs;
  })();

  // ── Hover state ──────────────────────────────────────────────────────────
  let hoverIdx = /** @type {number|null} */ (null);

  function onMouseMove(e) {
    if (!data.length) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const svgX = e.clientX - rect.left;
    const plotX = svgX - marginLeft;
    if (plotX < 0 || plotX > plotWidth) {
      hoverIdx = null;
      return;
    }
    const rawIndex =
      data.length > 1 ? (plotX / plotWidth) * (data.length - 1) : 0;
    const hoverIndex = Math.round(
      Math.max(0, Math.min(data.length - 1, rawIndex)),
    );
    hoverIdx = hoverIndex <= lastVisibleIdx ? hoverIndex : null;
  }

  function onMouseLeave() {
    hoverIdx = null;
  }

  function onTouchMove(e) {
    if (!data.length) return;
    e.preventDefault();
    const touch = e.touches[0];
    const rect = e.currentTarget.getBoundingClientRect();
    const svgX = touch.clientX - rect.left;
    const plotX = svgX - marginLeft;
    if (plotX < 0 || plotX > plotWidth) {
      hoverIdx = null;
      return;
    }
    const rawIndex =
      data.length > 1 ? (plotX / plotWidth) * (data.length - 1) : 0;
    const hoverIndex = Math.round(
      Math.max(0, Math.min(data.length - 1, rawIndex)),
    );
    hoverIdx = hoverIndex <= lastVisibleIdx ? hoverIndex : null;
  }

  function onTouchEnd() {
    hoverIdx = null;
  }

  $: hoverD = hoverIdx !== null ? data[hoverIdx] : null;
  $: hoverPt = hoverIdx !== null ? pts[hoverIdx] : null;

  // ── Tooltip ──────────────────────────────────────────────────────────────
  // Space between the selected day and the card beside it.
  const tooltipGap = 10;
  // Keeps the card compact on wide screens; longer text wraps.
  const tooltipMaxWidth = 240;
  $: hoverAdjustmentMin = hoverD?.adjustment_min || 0;

  // The card stands on the side of the selected day that has more room, and is
  // never wider than that room. Both halves of the rule are needed on a phone:
  // a card of fixed width fits on neither side of a day in the middle of a
  // narrow chart, so merely switching sides pushed it past the screen edge.
  $: tooltipOnRight = hoverPt ? hoverPt.x <= containerW / 2 : true;
  $: tooltipRoom = hoverPt
    ? (tooltipOnRight ? containerW - hoverPt.x : hoverPt.x) - tooltipGap
    : 0;

  // Measured, because wrapped text and an admin booking add lines.
  let tooltipHeight = 0;
  $: tooltipY = hoverPt
    ? Math.max(
        marginTop,
        Math.min(
          chartHeight - marginBottom - tooltipHeight,
          hoverPt.y - tooltipHeight / 2,
        ),
      )
    : 0;

  // ── Helpers ───────────────────────────────────────────────────────────────
  function fmtBal(min) {
    const isNegative = min < 0;
    const absoluteMinutes = Math.abs(min);
    const hours = Math.floor(absoluteMinutes / 60);
    const minutes = absoluteMinutes % 60;
    return formatHours(
      (isNegative ? "-" : "+") + hours + ":" + String(minutes).padStart(2, "0"),
    );
  }

  $: absCatBySlug = new Map($absenceCategories.map((c) => [c.slug, c]));

  // Use DB-stored category colors so chart bands match the calendar exactly.
  // A category the client doesn't know (e.g. deleted since the absence was
  // booked) falls back to the neutral masked colour.
  function absColor(kind, catBySlug) {
    return catBySlug.get(kind)?.color || MASKED_ABSENCE_COLOR;
  }

  function isWeekend(dateString) {
    const dayOfWeek = new Date(`${dateString}T00:00:00Z`).getUTCDay();
    return dayOfWeek === 0 || dayOfWeek === 6;
  }

  function dayBandColor(day, catBySlug) {
    if (day.absence) return absColor(day.absence, catBySlug);
    if (day.holiday) return HOLIDAY_COLOR;
    if (isWeekend(day.date)) return WEEKEND_COLOR;
    return null;
  }

  function dayContextLabel(day) {
    if (day.absence) return absenceKindLabel(day.absence);
    if (day.holiday) return day.holiday;
    if (isWeekend(day.date)) return $t("Weekend");
    return "";
  }

  // Legend: distinct absence/holiday/weekend kinds present in data
  $: legendItems = (() => {
    const seen = new Set();
    const items = [];
    for (const day of data) {
      if (day.absence && !seen.has(day.absence)) {
        seen.add(day.absence);
        items.push({
          key: day.absence,
          color: absColor(day.absence, absCatBySlug),
        });
      }
      if (day.holiday && !seen.has("__holiday__")) {
        seen.add("__holiday__");
        items.push({ key: "__holiday__", color: HOLIDAY_COLOR });
      }
      if (isWeekend(day.date) && !seen.has("__weekend__")) {
        seen.add("__weekend__");
        items.push({ key: "__weekend__", color: WEEKEND_COLOR });
      }
    }
    return items;
  })();
</script>

<!-- bind:clientWidth keeps PW in sync when the card resizes -->
<div bind:clientWidth={containerW} class="chart-root">
  {#if data.length === 0}
    <div class="zf-empty fs-14">
      {$t("No data.")}
    </div>
  {:else}
    <svg
      role="img"
      aria-label={$t("Flextime balance")}
      width={containerW}
      height={chartHeight}
      class="chart-svg"
      on:mousemove={onMouseMove}
      on:mouseleave={onMouseLeave}
      on:touchmove={onTouchMove}
      on:touchend={onTouchEnd}
    >
      <defs>
        <!-- clip to the full plot area (used for absence/holiday/weekend bands) -->
        <clipPath id="clip-plot-{chartInstanceId}">
          <rect
            x={marginLeft}
            y={marginTop}
            width={plotWidth}
            height={plotHeight}
          />
        </clipPath>
        <!-- clip above zero-line → positive area (green) -->
        <clipPath id="clip-above-{chartInstanceId}">
          <rect
            x={marginLeft}
            y={marginTop}
            width={plotWidth}
            height={clampedZeroY - marginTop}
          />
        </clipPath>
        <!-- clip below zero-line → negative area (red) -->
        <clipPath id="clip-below-{chartInstanceId}">
          <rect
            x={marginLeft}
            y={clampedZeroY}
            width={plotWidth}
            height={marginTop + plotHeight - clampedZeroY}
          />
        </clipPath>
      </defs>

      <!-- ── Absence / holiday / weekend vertical bands (only past/today) ── -->
      <!-- Each day's band starts at its own data point and extends to the
           following day's data point, so e.g. a Sat band spans [Sat, Sun] and
           a Sat+Sun weekend spans [Sat, Mon]. Consecutive same-colour days are
           merged into one rect. The last day extrapolates by one barWidth and
           is clipped to the plot area. -->
      <g clip-path="url(#clip-plot-{chartInstanceId})">
        {#each bandRuns as run (run.firstIdx)}
          {@const startX = pts[run.firstIdx].x}
          {@const endX =
            run.lastIdx + 1 < data.length
              ? pts[run.lastIdx + 1].x
              : pts[run.lastIdx].x + barWidth}
          <rect
            data-testid="flextime-band"
            x={startX}
            y={marginTop}
            width={endX - startX}
            height={plotHeight}
            fill={run.color}
            opacity="0.3"
          />
        {/each}
      </g>

      <!-- ── Y-axis grid lines & labels ── -->
      {#each yTicks as tick (tick)}
        {@const tickY = yOf(tick)}
        <line
          x1={marginLeft}
          y1={tickY}
          x2={containerW - marginRight}
          y2={tickY}
          stroke={tick === 0 ? "var(--border-strong)" : "var(--border)"}
          stroke-width={tick === 0 ? 1.2 : 0.6}
          stroke-dasharray={tick === 0 ? undefined : "3 3"}
        />
        <text
          x={marginLeft - 5}
          y={tickY}
          text-anchor="end"
          dominant-baseline="middle"
          font-size="10"
          fill={tick === 0 ? "var(--text-secondary)" : "var(--text-tertiary)"}
        >
          {formatHours(
            (tick >= 0 ? "+" : "-") + fmtDecimal(Math.abs(tick / 60), 2),
          )}
        </text>
      {/each}

      <!-- ── Area fill (green above / red below zero) ── -->
      {#if areaPath}
        <path
          d={areaPath}
          fill="var(--accent)"
          opacity="0.2"
          clip-path="url(#clip-above-{chartInstanceId})"
        />
        <path
          d={areaPath}
          fill="var(--danger)"
          opacity="0.2"
          clip-path="url(#clip-below-{chartInstanceId})"
        />
      {/if}

      <!-- ── Line ── -->
      {#if linePath}
        <path
          d={linePath}
          fill="none"
          stroke="var(--accent)"
          stroke-width="2"
          stroke-linejoin="round"
          stroke-linecap="round"
        />
      {/if}

      <!-- ── Axes ── -->
      <line
        x1={marginLeft}
        y1={chartHeight - marginBottom}
        x2={containerW - marginRight}
        y2={chartHeight - marginBottom}
        stroke="var(--border-strong)"
        stroke-width="1"
      />
      <line
        x1={marginLeft}
        y1={marginTop}
        x2={marginLeft}
        y2={chartHeight - marginBottom}
        stroke="var(--border)"
        stroke-width="1"
      />

      <!-- ── X-axis tick labels ── -->
      {#each xTicks as i (i)}
        <text
          x={pts[i].x}
          y={chartHeight - marginBottom + 14}
          text-anchor="middle"
          font-size="10"
          fill="var(--text-tertiary)"
        >
          {fmtDateShort(data[i].date)}
        </text>
      {/each}

      <!-- ── Crosshair ── -->
      {#if hoverPt && hoverD}
        <!-- Vertical crosshair line -->
        <line
          x1={hoverPt.x}
          y1={marginTop}
          x2={hoverPt.x}
          y2={chartHeight - marginBottom}
          stroke="var(--text-tertiary)"
          stroke-width="1"
          stroke-dasharray="4 3"
        />
        <!-- Horizontal crosshair line -->
        <line
          x1={marginLeft}
          y1={hoverPt.y}
          x2={containerW - marginRight}
          y2={hoverPt.y}
          stroke="var(--text-tertiary)"
          stroke-width="1"
          stroke-dasharray="4 3"
        />
        <!-- Dot on the curve -->
        <circle
          cx={hoverPt.x}
          cy={hoverPt.y}
          r="4"
          fill="var(--accent)"
          stroke="white"
          stroke-width="1.5"
        />
      {/if}
    </svg>

    <!-- ── Tooltip ── -->
    <!-- HTML rather than SVG, because SVG text does not wrap: a long holiday
         or category name ran out of the card. -->
    {#if hoverPt && hoverD}
      <div
        class="chart-tooltip"
        bind:offsetHeight={tooltipHeight}
        style:left={tooltipOnRight ? `${hoverPt.x + tooltipGap}px` : "auto"}
        style:right={tooltipOnRight
          ? "auto"
          : `${containerW - hoverPt.x + tooltipGap}px`}
        style:top={`${tooltipY}px`}
        style:max-width={`${Math.min(tooltipMaxWidth, tooltipRoom)}px`}
      >
        <!-- Date (+ absence/holiday/weekend label) -->
        <div class="chart-tooltip-date">
          {fmtDateWeekday(hoverD.date)}{dayContextLabel(hoverD)
            ? " · " + dayContextLabel(hoverD)
            : ""}
        </div>
        <div class="chart-tooltip-balance">
          {$t("Balance")}: {fmtBal(hoverD.cumulative_min)}
        </div>
        <div>{$t("Daily diff")}: {fmtBal(hoverD.diff_min)}</div>
        <!-- Admin booking: part of the daily diff above, named separately so
             a jump the worked hours cannot explain is never a mystery. -->
        {#if hoverAdjustmentMin}
          <div>
            {$t("Flextime adjustment")}: {fmtBal(hoverAdjustmentMin)}
          </div>
        {/if}
      </div>
    {/if}

    <!-- ── Legend ── -->
    {#if legendItems.length}
      <div class="chart-legend" style:padding-left={marginLeft + "px"}>
        {#each legendItems as item (item.key)}
          <div class="chart-legend-item">
            <div class="chart-swatch" style:background={item.color}></div>
            {item.key === "__holiday__"
              ? $t("Holidays")
              : item.key === "__weekend__"
                ? $t("Weekends")
                : absenceKindLabel(item.key)}
          </div>
        {/each}
      </div>
    {/if}
  {/if}
</div>

<style>
  /* Chart area: drags/taps should never select surrounding text. */
  .chart-root {
    /* The tooltip is placed relative to the chart. */
    position: relative;
    user-select: none;
    -webkit-user-select: none;
  }

  .chart-svg {
    display: block;
    overflow: visible;
  }

  .chart-tooltip {
    position: absolute;
    width: max-content;
    padding: 6px 9px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    box-shadow: var(--shadow-md);
    color: var(--text-tertiary);
    font-size: 0.6875rem;
    line-height: 1.5;
    overflow-wrap: anywhere;
    /* The chart underneath keeps following the pointer. */
    pointer-events: none;
  }

  .chart-tooltip-date {
    color: var(--text-primary);
    font-weight: 600;
  }

  .chart-tooltip-balance {
    color: var(--text-secondary);
  }

  .chart-legend {
    display: flex;
    gap: 14px;
    flex-wrap: wrap;
    margin-top: 4px;
  }

  .chart-legend-item {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 0.75rem;
    color: var(--text-secondary);
  }

  .chart-swatch {
    width: 12px;
    height: 12px;
    border-radius: 2px;
    opacity: 0.3;
    flex-shrink: 0;
  }
</style>
