import { computed, reactive } from "vue";
import { answerQuestion, onQuestion, type Question, type Reply } from "../ipc";

const queue = reactive<{ id: number; question: Question }[]>([]);

/** The question to show now; others wait for their turn. */
export const currentQuestion = computed(() => queue[0]);

export function listenForQuestions() {
  return onQuestion((id, question) => queue.push({ id, question }));
}

export function reply(answer: Reply) {
  const asked = queue.shift();
  if (asked) void answerQuestion(asked.id, answer);
}
