// The moments the panel is shown in, for pictures and for trying it out.
const claude = { status: 'ready', model: 'opus', models: [{ id: 'opus', name: 'Opus 5.6' }, { id: 'haiku', name: 'Haiku 5.5' }] };
const thumb = 'data:image/jpeg;base64,/9j/4AAQSkZJRgABAQEAYABgAAD/2wBDAAoHBwkHBgoJCAkLCwoMDxkQDw4ODx4WFxIZJCAmJSMgIyIoLTkwKCo2KyIjMkQyNjs9QEBAJjBGS0U+Sjk/QD3/2wBDAQsLCw8NDx0QEB09KSMpPT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT3/wAARCABIAEgDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwDS20bal20ba97mPP5SLbRtqXbRto5g5SLbRtqXbTkhaRtqKWPoBmk5pK7GoXINtG2rUlpNEuXidR6kVFtpRqxkrxdwcGtyLbRUu2iq5hcpPto21Lto21zcx0cpFto21Lto20cwcpGkRkdUUcscCugt7dLaIIgGe59ax4CI50c9AwzW6DkZFeDnVWfuw6HfgoR1fUCARgjINYmo2awShkGEft6Gtus/VGB8tO45NcmVVJxxCjHZ7m2KjF07sydtFS7aK+p5jyuUm20baw7jxbCuRbW7v7udoqg3iu9P3Y4FH+6T/WuN14op1II6vbRtrlU8WXgPzxQMPoQf51o2viu2kIW4ieEn+IHcP8aFXiwVSD6mztqzBdvEu1huUdPUVBDLFcxiSGRZEPdTmpNtKrCFaPLNXRvBuLvFlh9Q+X5E59SapOWkYsxyTUu2jbUUaFKh/DVipylP4mQ7aKm20V0cxnynmdFFFeaeeFFFPiiMrYHTuaAJ9PvrmxuA9qxBPVeob6iumk8Skwr5duBIR8245APt61gxxrGuFH/16dQqkloio1ZRVky9LrN7L1mKj0QYquby5brcTH6uahoqXJvqS5ye7LC392n3bmX/AL7NFV6KOZ9w5pdzLoooqgCtGGMRRgd+9FFTITH0UUVIgooooAKKKKAP/9k=';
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
  hears: { ...base, voice: { status: 'listening', caption: '' }, files: [{ id: 'f', name: 'Holiday plans.txt' }, { id: 'g', name: 'A picture with a very long name.png', thumb }] },
  says: { ...base, messages: [...talk, { id: '4', role: 'agent', text: 'Done. It is in your notes, 漢字 and 🎉 included.' }, { id: '5', role: 'notice', text: 'I can take that back.', fix: 'undo' }] },
  list: { ...base, claude: { ...claude, models: [...claude.models, { id: 'sonnet', name: 'Sonnet 5.6' }, { id: 'old', name: 'Opus 4.1', older: true }] } },
  absent: { ...base, claude: { status: 'absent', done: 0, total: 243e6, models: [], error: 'The download broke off. Is there a network?' } },
  gets: { ...base, claude: { status: 'installing', done: 88e6, total: 243e6, models: [] } },
  update: { ...base, messages: [{ id: '1', role: 'user', text: 'What is on this one?', files: [{ id: 'g', name: 'Hills.png', thumb }, { id: 'h', name: 'Notes from the trip.txt' }] }, { id: '2', role: 'agent', text: 'Hills in front of a low sun.' }], update: { status: 'loading', next: '0.24.0', done: 61, total: 100 } },
};
