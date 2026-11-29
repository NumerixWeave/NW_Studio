/**
 * Material-to-region assignment matrix: one row per mesh volume tag with a
 * single-material selector, plus a header badge when coverage is broken (gap,
 * overlap or stale tag). Renders disabled when no mesh is loaded.
 */

/** A material in the matrix; `regions` (volume tags) is mutated in place. */
export interface MaterialEntry {
  id: string;
  regions: number[];
}

export interface CoverageResult {
  ok: boolean;
  unassigned: number[];
  /** Tags that appear in two or more materials. */
  doubly_assigned: number[];
  /** Assigned tags absent from `volumeTags` (e.g. after a mesh swap); empty when there is no mesh. */
  stale: number[];
}

/** Check that each volume tag has exactly one material and no material references an unknown tag. */
export function checkRegionCoverage(
  materials: MaterialEntry[],
  volumeTags: number[]
): CoverageResult {
  if (volumeTags.length === 0) {
    return { ok: true, unassigned: [], doubly_assigned: [], stale: [] };
  }

  const count = new Map<number, number>();
  for (const tag of volumeTags) {
    count.set(tag, 0);
  }
  const staleSet = new Set<number>();
  for (const mat of materials) {
    for (const tag of mat.regions) {
      if (count.has(tag)) {
        count.set(tag, (count.get(tag) ?? 0) + 1);
      } else {
        staleSet.add(tag);
      }
    }
  }

  const unassigned: number[] = [];
  const doubly_assigned: number[] = [];
  for (const tag of volumeTags) {
    const c = count.get(tag) ?? 0;
    if (c === 0) unassigned.push(tag);
    else if (c >= 2) doubly_assigned.push(tag);
  }

  const stale = [...staleSet].sort((a, b) => a - b);

  return {
    ok: unassigned.length === 0 && doubly_assigned.length === 0 && stale.length === 0,
    unassigned,
    doubly_assigned,
    stale,
  };
}

/** Render the assignment table; `onChange` fires after every edit with the mutated materials. */
export function renderRegionMatrix(
  materials: MaterialEntry[],
  volumeTags: number[],
  container: HTMLElement,
  onChange: (materials: MaterialEntry[]) => void
): void {
  container.replaceChildren();

  const noMesh = volumeTags.length === 0;

  if (noMesh) {
    renderNoMeshNudge(container);
    return;
  }

  const staleTags = checkRegionCoverage(materials, volumeTags).stale;

  const wrapper = document.createElement("div");
  wrapper.className = "region-matrix-wrapper";

  const header = document.createElement("div");
  header.className = "region-matrix-header";

  const title = document.createElement("span");
  title.className = "region-matrix-title";
  title.textContent = "Volume-tag assignments";
  header.appendChild(title);

  const domain = document.createElement("span");
  domain.className = "region-domain-chip";
  domain.setAttribute("data-target-domain", "volume-tag");
  domain.textContent = "Volume tags";
  header.appendChild(domain);

  const badge = document.createElement("span");
  badge.id = "region-matrix-badge";
  badge.className = "region-matrix-badge";
  badge.setAttribute("data-coverage", "ok");
  badge.hidden = true;
  header.appendChild(badge);

  wrapper.appendChild(header);

  const tools = document.createElement("div");
  tools.className = "region-matrix-tools";
  const search = document.createElement("input");
  search.type = "search";
  search.placeholder = "Filter volume tags or materials";
  search.setAttribute("aria-label", "Filter volume-tag assignments");
  tools.appendChild(search);
  const count = document.createElement("span");
  count.textContent = `${volumeTags.length} volume tag${volumeTags.length === 1 ? "" : "s"}`;
  tools.appendChild(count);
  wrapper.appendChild(tools);

  const tableWrap = document.createElement("div");
  tableWrap.className = "region-matrix-scroll";
  const table = document.createElement("table");
  table.className = "region-matrix-table";
  table.setAttribute("data-widget", "region-matrix");

  const thead = document.createElement("thead");
  const headRow = document.createElement("tr");
  for (const heading of ["Volume tag", "Material mapping", "Status"]) {
    const th = document.createElement("th");
    th.textContent = heading;
    headRow.appendChild(th);
  }
  thead.appendChild(headRow);
  table.appendChild(thead);

  // An existing overlap stays as an explicit invalid option until the user resolves it.
  const tbody = document.createElement("tbody");
  for (const tag of volumeTags) {
    const owners = ownersForTag(materials, tag);
    const tr = document.createElement("tr");
    tr.setAttribute("data-region-row", String(tag));
    tr.setAttribute(
      "data-assignment-state",
      owners.length === 0 ? "unassigned" : owners.length > 1 ? "overlap" : "assigned"
    );

    const tdLabel = document.createElement("td");
    tdLabel.textContent = String(tag);
    tdLabel.className = "region-matrix-label";
    tr.appendChild(tdLabel);

    const assignmentCell = document.createElement("td");
    assignmentCell.className = "region-matrix-cell";
    const select = document.createElement("select");
    select.setAttribute("data-region-assignment", String(tag));
    select.setAttribute("data-tag", String(tag));
    if (owners.length === 1) select.setAttribute("data-material", owners[0].id);
    const blank = document.createElement("option");
    blank.value = "";
    blank.textContent = "— Unassigned —";
    select.appendChild(blank);
    if (owners.length > 1) {
      const overlap = document.createElement("option");
      overlap.value = "__overlap__";
      overlap.textContent = `Multiple: ${owners.map((owner) => owner.id).join(", ")}`;
      overlap.setAttribute("data-overlap-assignment", "");
      select.appendChild(overlap);
    }
    materials.forEach((material) => {
      const option = document.createElement("option");
      option.value = material.id;
      option.textContent = material.id;
      option.setAttribute("data-material-id", material.id);
      select.appendChild(option);
    });
    select.value = owners.length === 1 ? owners[0].id : owners.length > 1 ? "__overlap__" : "";
    if (owners.length !== 1) select.setAttribute("aria-invalid", "true");
    select.addEventListener("change", () => {
      if (select.value === "__overlap__") return;
      const ownerId = select.value === "" ? null : select.value;
      setTagOwner(materials, tag, ownerId);
      updateBadge(badge, materials, volumeTags);
      onChange(materials);
    });
    assignmentCell.appendChild(select);
    tr.appendChild(assignmentCell);

    const statusCell = document.createElement("td");
    const status = document.createElement("span");
    status.className = "region-assignment-status";
    if (owners.length === 0) {
      status.classList.add("region-assignment-status--error");
      status.textContent = "Unassigned";
    } else if (owners.length > 1) {
      status.classList.add("region-assignment-status--error");
      status.textContent = "Overlap";
    } else {
      status.textContent = "Assigned";
    }
    statusCell.appendChild(status);
    tr.appendChild(statusCell);

    tbody.appendChild(tr);
  }
  table.appendChild(tbody);
  tableWrap.appendChild(table);
  wrapper.appendChild(tableWrap);

  search.addEventListener("input", () => {
    const query = search.value.trim().toLocaleLowerCase();
    for (const row of tbody.querySelectorAll<HTMLTableRowElement>("[data-region-row]")) {
      row.hidden = query.length > 0 && !row.textContent?.toLocaleLowerCase().includes(query);
    }
  });

  if (staleTags.length > 0) {
    wrapper.appendChild(renderStaleAssignments(materials, staleTags, volumeTags, badge, onChange));
  }
  container.appendChild(wrapper);

  updateBadge(badge, materials, volumeTags);
}

function ownersForTag(materials: MaterialEntry[], tag: number): MaterialEntry[] {
  return materials.filter((material) => material.regions.includes(tag));
}

function setTagOwner(materials: MaterialEntry[], tag: number, ownerId: string | null): void {
  const owner = ownerId === null ? null : materials.find((material) => material.id === ownerId);
  materials.forEach((material) => {
    material.regions = material.regions.filter((region) => region !== tag);
    if (owner === material) material.regions.push(tag);
    material.regions.sort((a, b) => a - b);
  });
}

function renderStaleAssignments(
  materials: MaterialEntry[],
  staleTags: number[],
  volumeTags: number[],
  badge: HTMLElement,
  onChange: (materials: MaterialEntry[]) => void
): HTMLElement {
  const section = document.createElement("section");
  section.className = "region-stale-assignments";
  section.setAttribute("data-stale-assignments", "");
  const heading = document.createElement("h4");
  heading.textContent = "Stale assignments";
  section.appendChild(heading);
  const note = document.createElement("p");
  note.textContent = "These volume tags are persisted in the config but absent from the loaded mesh.";
  section.appendChild(note);

  for (const tag of staleTags) {
    for (const owner of ownersForTag(materials, tag)) {
      const row = document.createElement("div");
      row.className = "region-stale-row";
      row.setAttribute("data-stale-tag", String(tag));
      row.setAttribute("data-material", owner.id);
      const text = document.createElement("span");
      text.textContent = `Volume ${tag} · ${owner.id}`;
      const remove = document.createElement("button");
      remove.type = "button";
      remove.textContent = "Remove stale assignment";
      remove.addEventListener("click", () => {
        owner.regions = owner.regions.filter((region) => region !== tag);
        row.remove();
        updateBadge(badge, materials, volumeTags);
        onChange(materials);
      });
      row.append(text, remove);
      section.appendChild(row);
    }
  }
  return section;
}

function updateBadge(
  badge: HTMLElement,
  materials: MaterialEntry[],
  volumeTags: number[]
): void {
  const result = checkRegionCoverage(materials, volumeTags);
  if (result.ok) {
    badge.hidden = true;
    badge.setAttribute("data-coverage", "ok");
    badge.textContent = "";
  } else {
    badge.hidden = false;
    badge.setAttribute("data-coverage", "error");
    const parts: string[] = [];
    if (result.unassigned.length > 0) {
      parts.push(`unassigned: ${result.unassigned.join(", ")}`);
    }
    if (result.doubly_assigned.length > 0) {
      parts.push(`overlap: ${result.doubly_assigned.join(", ")}`);
    }
    if (result.stale.length > 0) {
      parts.push(`stale: ${result.stale.join(", ")}`);
    }
    badge.textContent = `Coverage error — ${parts.join("; ")}`;
  }
}

function renderNoMeshNudge(container: HTMLElement): void {
  const nudge = document.createElement("div");
  nudge.className = "region-matrix-no-mesh";
  nudge.setAttribute("data-coverage", "no-mesh");
  nudge.textContent = "Load a mesh to assign regions.";
  container.appendChild(nudge);
}
