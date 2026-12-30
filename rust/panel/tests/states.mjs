// The moments the panel is shown in, for pictures and for trying it out.
const claude = { status: 'ready', model: 'opus', models: [{ id: 'opus', name: 'Opus 5.6' }, { id: 'haiku', name: 'Haiku 5.5' }] };
const base = { phase: 'idle', status: '', messages: [], files: [], plan: [], approval: null, question: null, voice: { status: 'off', caption: '' }, claude, glass: true, task: null };
const talk = [
  { id: '1', role: 'user', text: 'Find the cheapest flight to Lisbon in March and put it into my notes' },
  { id: '2', role: 'agent', text: 'I found three. The cheapest leaves on 12 March at 7:40 and costs 84 euros with one bag. Shall I write that one down?' },
  { id: '3', role: 'user', text: 'Yes, that one' },
];
export const states = {
  rest: base,
  works: { ...base, phase: 'thinking', status: 'Opening your notes', messages: talk, task: { steps: 4 }, plan: [{ title: 'Find the flights', status: 'done' }, { title: 'Write down the cheapest one', status: 'doing' }, { title: 'Check it', status: 'todo' }] },
  asks: { ...base, phase: 'approval', status: 'Waiting', messages: talk, task: { steps: 7 }, approval: { id: 'a', category: 'send', action: 'Send the message to Dana', reason: 'It goes out right away and cannot be taken back.', detail: 'Hi Dana, I booked the flight on 12 March. See you there!' } },
  hears: { ...base, voice: { status: 'listening', caption: '' }, files: [{ id: 'f', name: 'Holiday plans.txt' }, { id: 'g', name: 'A picture with a very long name.png' }] },
  says: { ...base, messages: [...talk, { id: '4', role: 'agent', text: 'Done. It is in your notes, 漢字 and 🎉 included.' }, { id: '5', role: 'notice', text: 'I can take that back.', fix: 'undo' }] },
};
