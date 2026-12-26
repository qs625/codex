import { forwardRef, type TextareaHTMLAttributes } from "react";

export type TextareaProps = TextareaHTMLAttributes<HTMLTextAreaElement>;

export const Textarea = forwardRef<HTMLTextAreaElement, TextareaProps>(
  function Textarea({ className, ...props }, ref) {
    const classes = ["ui-textarea", className].filter(Boolean).join(" ");
    return <textarea ref={ref} {...props} className={classes} />;
  },
);
