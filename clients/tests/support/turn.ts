import { setup, row, second, side, history } from "../support/session-bridge";
import { windowTurns } from "../../apps/desktop/vue/actions/turn";
import { windowStreams, createFeed } from "../../apps/desktop/vue/actions/streams";

export async function fixture(stage?: Parameters<typeof setup>[1]) {
  const f = await setup(true, stage ?? (async () => "blob"));
  const turns = windowTurns();
  const streams = windowStreams();
  const api = () => f.directory.sessions("R", f.node().epoch)!;
  function sync() {
    const feeds = streams.sync(f.node(), api());
    return turns.sync(f.node(), api(), feeds);
  }
  function open(key = "s") {
    const bind = sync()!;
    const target = f.node().sessions.find(r => r.sessionId === key)!;
    const feed = createFeed("R", target, api());
    const turn = bind(feed)!;
    const ready = feed.load(false);
    f.reply("session_history_page", { ...history(), sessionId: key });
    f.reply("session_subagents_list", { ...side, sessionId: key,
      subagents: side.subagents.map(entry => ({ ...entry, parentSessionId: key })) });
    return { feed, turn, ready };
  }
  const { turn, ready, feed } = open();
  await ready;
  const update = (changes: object) => { f.push([{ ...row, ...changes }, second]); sync(); };
  const commands = (action: string) => f.commands().filter(c => c.command.action === action);
  const finish = () => { turns.dispose(); streams.dispose(); f.dispose(true); };
  return { ...f, turns, streams, turn, feed, open, sync, update, commands, finish, state: turn.state };
}
