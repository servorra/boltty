// A sample for the editor gates.
interface Named {
  name: string;
}
function greet(who: Named): string {
  return "hello " + who.name;
}
const count: number = 42;
