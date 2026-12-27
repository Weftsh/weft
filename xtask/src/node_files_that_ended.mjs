// A reporter for `node --test`: what each test file printed that ended in failure outside its tests, as one that does
// not load does. Node's own reporter prints that among what every file printed, and says only 'test failed' of the file.
export default async function* ended(events) {
  const printed = new Map();
  for await (const { type, data } of events) {
    if (type === "test:stdout" || type === "test:stderr") {
      printed.set(data.file, (printed.get(data.file) ?? "") + data.message);
    } else if (type === "test:fail" && "exitCode" in data.details.error) {
      const { exitCode, signal } = data.details.error;
      const how = signal ? `signal ${signal}` : `exit code ${exitCode}`;
      yield `${data.name} ended with ${how}, and printed:\n${printed.get(data.name) ?? "nothing\n"}\n`;
    }
  }
}
