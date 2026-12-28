package io.github.benbahrenburg.rulebearing.junit5;

/**
 * Rulebearing could not be run, or its run cannot be trusted. The message names the cause and the
 * fix; it is never a pass (docs/adr/0008-exit-code-contract.md).
 */
public final class RulebearingException extends RuntimeException {
  private static final long serialVersionUID = 1L;

  /**
   * An exception with a message.
   *
   * @param message what went wrong and how to fix it
   */
  public RulebearingException(String message) {
    super(message);
  }

  /**
   * An exception with a message and its cause.
   *
   * @param message what went wrong and how to fix it
   * @param cause the cause
   */
  public RulebearingException(String message, Throwable cause) {
    super(message, cause);
  }
}
