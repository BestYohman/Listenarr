namespace Listenarr.Infrastructure.Library.Moving;

/// <summary>The destination cannot take the book, found before the move wrote anything.</summary>
internal sealed class MoveTargetOccupiedException(string publicMessage)
    : InvalidOperationException(publicMessage);
