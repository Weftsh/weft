/** Class names, leaving out what is not set. */
export function cx(...names: readonly (string | false | null | undefined)[]): string {
  return names.filter(Boolean).join(" ");
}

// What a shared control wears, and what the page that uses it asks for. Joined as they are, the order of the stylesheet
// decides between `h-10` and the page's `h-auto`, whatever order they are written in: the repository picker's rows were
// centred twice over it. A control's own classes carry the variant `own:` (`dashboard/app/globals.css`), which takes the
// weight off the class but not off a state: the page's `h-auto` wins over `own:h-10`, while `own:disabled:opacity-50` dims
// a disabled control whatever opacity its page asks for, unless the page asks under `disabled:` too. Neither function here
// takes a class written without `own:`, and ESLint refuses a page's `className` joined any other way.

declare const mark: unique symbol;

/** Classes a control wears unless its page says otherwise, each written `own:`. Made by `own` alone. */
export type Own = string & { readonly [mark]: true };

type Marks<Word extends string> = Word extends "" | `own:${string}` ? never : Word;

/** The words of `Names` written without `own:`. */
type Bare<Names extends string> = string extends Names
  ? "a class that is not written out"
  : Names extends `${infer Word} ${infer Rest}`
    ? Marks<Word> | Bare<Rest>
    : Marks<Names>;

type Marked<Names extends string> = Names extends Own
  ? Names
  : [Bare<Names>] extends [never]
    ? Names
    : `Write own:${Bare<Names>}, or the page's own class may lose to it`;

type Join<Names extends readonly string[]> = { readonly [At in keyof Names]: Marked<Names[At]> };

/** A control's own classes. */
export const own = cx as <const Names extends readonly string[]>(...names: Join<Names>) => Own;

/** A control's own classes with the page's, which win, each over those of the same state. */
export const dressed = cx as <const Names extends string>(control: Marked<Names>, page?: string) => string;
