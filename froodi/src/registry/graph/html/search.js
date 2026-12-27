const tools = document.getElementById("tools");
const search = tools.querySelector('[type="search"]');
const full = tools.querySelector('[type="checkbox"]');
const count = tools.querySelector("output");
const trees = document.querySelectorAll(".trees > li, section li");

// A short label must still identify the same type everywhere in the diagram.
const names = new Map();
const labels = Array.from(document.querySelectorAll("code"), code => {
    const name = code.textContent;
    const path = name.match(/^([\w:]+)<.+>$/);
    const short = path && name.length > 25 ? path[1].split("::").slice(-2).join("::") : name;
    if (!names.has(short)) names.set(short, name);
    if (names.get(short) !== name) names.set(short, null);
    return {code, name, short};
});

function showNames() {
    for (const {code, name, short} of labels) {
        const compact = short !== name && names.get(short) === name;
        if (compact) {
            full.parentElement.hidden = false;
            code.title = name;
        }
        // Break long Rust paths at module and type-argument boundaries.
        const text = compact && !full.checked ? short : name;
        code.replaceChildren();
        for (const part of text.split(/(?=<)|(?<=::)/)) {
            if (code.firstChild) code.append(document.createElement("wbr"));
            code.append(part);
        }
    }
    filter();
}

function filter() {
    const term = search.value.trim().toLowerCase();
    let matches = 0;
    for (const tree of trees) {
        let visible = !term;
        for (const node of tree.querySelectorAll(".node")) {
            const match = term && node.querySelector("code").textContent.toLowerCase().includes(term);
            node.classList.toggle("match", Boolean(match));
            if (match) {
                visible = true;
                if (node.id) matches++;
            }
        }
        tree.hidden = !visible;
    }
    const isolated = document.querySelector("section");
    if (isolated) isolated.hidden = !isolated.querySelector("li:not([hidden])");
    count.textContent = term ? matches + (matches === 1 ? " match" : " matches") : "";
}

tools.hidden = false;
showNames();
search.addEventListener("input", filter);
search.addEventListener("keydown", event => {
    if (event.key === "Enter") document.querySelector(".match[id]")?.scrollIntoView({block: "center"});
});
full.addEventListener("change", showNames);
document.addEventListener("click", event => {
    // Following a reference must also reveal targets hidden by the filter.
    if (event.target.closest("a") && search.value) {
        search.value = "";
        filter();
    }
});
