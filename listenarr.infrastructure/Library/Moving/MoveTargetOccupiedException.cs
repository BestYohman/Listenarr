namespace Listenarr.Infrastructure.Library.Moving;

/// <summary>The destination already holds a different file, found before the move wrote anything.</summary>
internal sealed class MoveTargetOccupiedException()
    : InvalidOperationException(MoveJobPublicProjection.TargetOccupied);
