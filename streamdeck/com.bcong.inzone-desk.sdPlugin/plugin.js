// Stream Deck이 켜 주는 플러그인. 실행 중인 INZONE Desk에 1초마다 상태를 묻고 단추에 그린다.
// 다른 패키지 없이 Stream Deck에 들어 있는 Node 24만 쓴다.
"use strict";
const net = require("node:net");
const icons = require("./icons.js");

const PIPE = process.env.INZONE_DESK_PIPE || String.raw`\\.\pipe\inzone-desk`;
const PREFIX = "com.bcong.inzone-desk.";
const EVERY = 1000;
const DARK = { back: "#161615", text: "#FAF9F5", muted: "#A9A79D", track: "#45443F", low: "#F5B041", charging: "#5DD394" };

const args = {};
for (let i = 2; i + 1 < process.argv.length; i += 2) args[process.argv[i].replace(/^-+/, "")] = process.argv[i + 1];

/** 화면에 있는 단추: context → { kind, buds, drawn } */
const keys = new Map();
/** 마지막으로 받은 상태. 프로그램이 꺼져 있으면 null */
let state = null;

// ---- INZONE Desk 쪽: 한 줄을 보내면 한 줄이 온다 ----

let pipe = null;
let waiting = [];

function drop() {
  const lost = waiting;
  waiting = [];
  if (pipe) pipe.destroy();
  pipe = null;
  for (const done of lost) done(null);
}

function ask(request) {
  return new Promise((done) => {
    if (!pipe) {
      let rest = "";
      const mine = net.connect(PIPE);
      pipe = mine;
      mine.setEncoding("utf8");
      const gone = () => pipe === mine && drop();
      mine.on("error", gone);
      mine.on("close", gone);
      // 답이 오래 없으면 끊고 다음에 새로 잇는다
      mine.setTimeout(6000, gone);
      mine.on("data", (text) => {
        rest += text;
        for (let end = rest.indexOf("\n"); end >= 0; end = rest.indexOf("\n")) {
          const line = rest.slice(0, end);
          rest = rest.slice(end + 1);
          let answer = null;
          try {
            answer = JSON.parse(line);
          } catch {
            return gone();
          }
          waiting.shift()?.(answer);
        }
      });
    }
    waiting.push(done);
    pipe.write(JSON.stringify(request) + "\n");
  });
}

let asking = false;
async function refresh() {
  if (asking || keys.size === 0) return;
  asking = true;
  state = await ask({});
  asking = false;
  drawAll();
}

// ---- 그림 ----

const escape = (text) => String(text).replace(/[<>&"]/g, (c) => `&#${c.charCodeAt(0)};`);
const text = (x, y, size, color, content, more = "") =>
  `<text x="${x}" y="${y}" font-family="Malgun Gothic, Segoe UI, sans-serif" font-size="${size}" fill="${color}" text-anchor="middle" ${more}>${escape(content)}</text>`;
const icon = (name, x, y, side, color) =>
  `<g transform="translate(${x} ${y}) scale(${side / 24})" fill="none" stroke="${color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${icons[name].replaceAll("currentColor", color)}</g>`;
const key = (inside) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 144 144"><rect width="144" height="144" fill="${DARK.back}"/>${inside}</svg>`;

/** 어두운 바탕에서 보이는 버즈 색. 블랙처럼 묻히면 글자색을 쓴다. */
function accent(buds) {
  const bright = (color) => {
    const [r, g, b] = [1, 3, 5].map((at) => parseInt(color.slice(at, at + 2), 16));
    return 0.3 * r + 0.6 * g + 0.1 * b;
  };
  return buds.colors.find((color) => bright(color) > 100) || DARK.text;
}

/** 긴 이름은 앞의 제품 이름을 빼고, 그래도 길면 자른다. */
function short(name) {
  const cut = name.replace(/^INZONE Buds\s+/, "") || name;
  // 한글은 영어보다 두 배쯤 넓다
  const wide = (letters) => letters.reduce((sum, c) => sum + (c > "\u1100" ? 2 : 1.1), 0);
  const letters = [...cut];
  if (wide(letters) <= 12) return cut;
  while (wide(letters) > 10) letters.pop();
  return letters.join("").trim() + "…";
}

function side(letter, part, x, color) {
  const known = part.percent !== null;
  const sure = part.live || part.estimated;
  const low = part.live && !part.charging && part.percent <= 20;
  const shade = part.charging ? DARK.charging : low ? DARK.low : sure ? color : DARK.muted;
  const about = part.estimated ? "약" : "";
  const width = known ? Math.round(56 * part.percent / 100) : 0;
  return (
    text(x + 28, 58, 17, DARK.muted, `${about ? about + " " : ""}${letter}`) +
    text(x + 28, 90, 32, sure ? DARK.text : DARK.muted, known ? part.percent : "–", 'font-weight="bold"') +
    `<rect x="${x}" y="99" width="56" height="7" rx="3.5" fill="${DARK.track}"/>` +
    (width ? `<rect x="${x}" y="99" width="${Math.max(width, 7)}" height="7" rx="3.5" fill="${shade}"/>` : "")
  );
}

function drawBattery(buds) {
  const color = buds.linked ? accent(buds) : DARK.muted;
  const box = buds.parts[2];
  const shade = box.charging ? DARK.charging : DARK.muted;
  return key(
    text(72, 30, 20, color, short(buds.name), 'font-weight="bold"') +
      side("L", buds.parts[0], 11, color) +
      side("R", buds.parts[1], 77, color) +
      (box.percent === null
        ? ""
        : icon(box.charging ? "battery-charging" : "case", 34, 115, 20, shade) + text(86, 132, 18, shade, `${box.percent}%`)),
  );
}

const sign = (name, color, line, below) =>
  key(icon(name, 46, 18, 52, color) + text(72, 98, 21, DARK.text, line, 'font-weight="bold"') + text(72, 126, 17, DARK.muted, below));

function draw({ kind, buds: chosen }) {
  if (!state) return sign("power-off", DARK.muted, "꺼져 있음", "INZONE Desk");
  const buds = chosen ? state.buds.find((b) => b.id === chosen) : state.buds.find((b) => b.main) || state.buds[0];
  if (!buds) return sign("headphones", DARK.muted, "동글 없음", "INZONE Buds");
  if (kind === "battery") return drawBattery(buds);
  const name = short(buds.name);
  if (!buds.linked) return sign(kind === "output" ? "arrow-left-right" : "headphones", DARK.muted, "연결 안 됨", name);
  const color = accent(buds);
  switch (kind) {
    case "output": {
      const playing = chosen ? buds.playing && buds : state.buds.find((b) => b.playing);
      return sign("arrow-left-right", playing ? accent(playing) : DARK.muted, playing ? short(playing.name) : name, playing ? "소리 출력 중" : "눌러서 듣기");
    }
    case "noise": {
      const [picture, line] = [["ban", "끔"], ["audio-lines", "소음 캔슬링"], ["wind", "주변 소리"]][buds.noise] || ["audio-lines", "확인 중"];
      return sign(picture, buds.noise ? color : DARK.muted, line, name);
    }
    case "mic":
      if (buds.muted === null) return sign("mic", DARK.muted, "확인 중", name);
      return buds.muted ? sign("mic-off", DARK.low, "음소거", name) : sign("mic", color, "마이크 켜짐", name);
    default:
      return sign(kind === "volume-up" ? "volume-2" : "volume-1", color, buds.volume === null ? "확인 중" : `${buds.volume} / 30`, name);
  }
}

function drawAll() {
  for (const [context, one] of keys) {
    const image = draw(one);
    if (image === one.drawn) continue;
    one.drawn = image;
    send({ event: "setImage", context, payload: { image: "data:image/svg+xml," + encodeURIComponent(image), target: 0 } });
  }
}

// ---- Stream Deck 쪽 ----

const deck = new WebSocket(`ws://127.0.0.1:${args.port}`);
const send = (message) => deck.readyState === WebSocket.OPEN && deck.send(JSON.stringify(message));

deck.addEventListener("open", () => send({ event: args.registerEvent, uuid: args.pluginUUID }));
// Stream Deck이 꺼지면 함께 끝난다
deck.addEventListener("close", () => process.exit(0));
deck.addEventListener("error", () => process.exit(1));
deck.addEventListener("message", async ({ data }) => {
  const { event, action = "", context, payload = {} } = JSON.parse(data);
  const kind = action.slice(PREFIX.length);
  switch (event) {
    case "willAppear":
      keys.set(context, { kind, buds: payload.settings?.buds || "" });
      return state ? drawAll() : refresh();
    case "willDisappear":
      keys.delete(context);
      // 보이는 단추가 없으면 묻지 않는다
      if (keys.size === 0) drop();
      return;
    case "didReceiveSettings": {
      const one = keys.get(context);
      if (one) one.buds = payload.settings?.buds || "";
      return drawAll();
    }
    case "keyDown": {
      const buds = payload.settings?.buds || undefined;
      const answer = await ask({ action: kind === "battery" ? "window" : kind, buds });
      state = answer;
      if (!answer || answer.error) send({ event: "showAlert", context });
      return drawAll();
    }
    case "sendToPlugin": {
      const answer = await ask({});
      const list = answer?.buds.map(({ id, name }) => ({ id, name })) ?? null;
      return send({ event: "sendToPropertyInspector", context, payload: { list } });
    }
  }
});
setInterval(refresh, EVERY);
